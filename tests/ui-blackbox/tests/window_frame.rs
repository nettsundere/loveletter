//! Blackbox UI test: the main window opens at the size that the person left
//! it at. The first run makes the window wider than it starts and quits
//! through the app's own Quit, which is the path that closes no window. The
//! second run finds the window that wide. The size lives in the app's own
//! `settings.json`, beside the language that the test fixed there, and the
//! language is still there afterwards. On the Mac, the Window menu holds the
//! items that every Mac app has.
#![cfg(feature = "ui")]
#![allow(clippy::expect_used, clippy::unwrap_used)]

use loveletter_ui_blackbox::{Platform, Scenario, Step, run};
use loveletter_ui_ids as ids;
use serde_json::Value;

/// Wider than the window starts on either platform, and narrower than the
/// screens that the suite runs on.
const WIDE: f64 = 980.0;

#[test]
fn the_main_window_opens_at_the_size_it_was_left_at() {
    let dir = tempfile::tempdir().unwrap();
    loveletter_ui_blackbox::cli_ok(
        None,
        &[
            "font",
            "new",
            dir.path().to_str().unwrap(),
            "--family",
            "Demo",
        ],
    )
    .unwrap_or_else(|e| panic!("{e:#}"));
    let ds = dir.path().join("Demo.designspace");

    let first = Scenario {
        name: "window_frame",
        font: Some(ds.clone()),
        steps: vec![
            Step::ExpectPresent(ids::WINDOW_MAIN),
            // The Window menu of a Mac app: Minimize, Zoom, Bring All to
            // Front.
            Step::OnlyOn(
                Platform::MacOs,
                Box::new(Step::ExpectPresent(ids::MENU_WINDOW_MINIMIZE)),
            ),
            Step::OnlyOn(
                Platform::MacOs,
                Box::new(Step::ExpectPresent(ids::MENU_WINDOW_ZOOM)),
            ),
            Step::OnlyOn(
                Platform::MacOs,
                Box::new(Step::ExpectPresent(ids::MENU_WINDOW_FRONT)),
            ),
            Step::Resize(ids::WINDOW_MAIN, WIDE, 640.0),
            Step::ExpectWidthAtLeast(ids::WINDOW_MAIN, WIDE - 20.0),
        ],
        env: Vec::new(),
    };
    run(&first).unwrap_or_else(|e| panic!("{e:#}"));

    // Quit wrote the size, and kept what the file held before.
    let settings = loveletter_ui_blackbox::config_dir().join("settings.json");
    let kept: Value = serde_json::from_slice(&std::fs::read(&settings).unwrap()).unwrap();
    assert!(kept["window_frame"].is_string(), "{kept}");
    assert_eq!(kept["language"], "en", "{kept}");

    let second = Scenario {
        name: "window_frame",
        font: Some(ds),
        steps: vec![
            Step::ExpectPresent(ids::WINDOW_MAIN),
            Step::ExpectWidthAtLeast(ids::WINDOW_MAIN, WIDE - 20.0),
        ],
        env: Vec::new(),
    };
    run(&second).unwrap_or_else(|e| panic!("{e:#}"));
}
