//! Blackbox UI test: the app launches, exposes its main window and status label through
//! the accessibility tree, and quits through its own Quit action.
#![cfg(feature = "ui")]
#![allow(clippy::expect_used, clippy::unwrap_used)]

use loveletter_ui_blackbox::{Scenario, Step, run};
use loveletter_ui_ids as ids;

#[test]
fn launch_and_quit() {
    let scenario = Scenario {
        name: "launch_and_quit",
        font: None,
        steps: vec![
            Step::ExpectPresent(ids::WINDOW_MAIN),
            Step::ExpectValue(ids::STATUS_LABEL, "No font open".into()),
            Step::ExpectValue(ids::PREVIEW_TEXT, ids::PREVIEW_DEFAULT_TEXT.into()),
            Step::ExpectValue(ids::PREVIEW_VIEW, ids::preview_value("-")),
        ],
        env: Vec::new(),
    };
    run(&scenario).unwrap_or_else(|e| panic!("{e:#}"));
}
