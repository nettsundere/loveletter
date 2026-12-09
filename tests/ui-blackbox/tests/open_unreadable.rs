//! Blackbox UI test: the app refuses a font that it cannot read (a glyph that
//! holds a value from a newer Loveletter). An alert names the glyph and says
//! what to do, and the status line shows the same text. The app stays open
//! after the alert is dismissed: it never vanishes on a font that it cannot
//! open.
#![cfg(feature = "ui")]
#![allow(clippy::expect_used, clippy::unwrap_used)]

use loveletter_ui_blackbox::{Scenario, Step, run};
use loveletter_ui_ids as ids;

#[test]
fn a_font_the_app_cannot_read_is_explained_and_the_app_stays_up() {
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
    let glif = dir.path().join("Demo-Regular.ufo/glyphs/a.glif");
    let text = std::fs::read_to_string(&glif).unwrap();
    let edited = text.replacen(
        "<key>ligature_kind</key>\n\t\t\t\t<string>liga</string>",
        "<key>ligature_kind</key>\n\t\t\t\t<string>from_the_future</string>",
        1,
    );
    assert_ne!(
        edited, text,
        "the glyph lib shape changed; update this test"
    );
    std::fs::write(&glif, edited).unwrap();

    let scenario = Scenario {
        name: "open_unreadable",
        font: Some(dir.path().join("Demo.designspace")),
        steps: vec![
            Step::ExpectPresent(ids::OPEN_FAILED_ALERT),
            Step::ExpectValueContains(ids::STATUS_LABEL, "Could not open the font".into()),
            Step::ExpectValueContains(ids::STATUS_LABEL, "glyph `a`".into()),
            Step::ExpectValueContains(ids::STATUS_LABEL, "newer Loveletter".into()),
            // Pressing OK dismisses the alert; the window stays open.
            Step::Press(ids::OPEN_FAILED_OK),
            Step::ExpectPresent(ids::WINDOW_MAIN),
            Step::ExpectValueContains(ids::STATUS_LABEL, "Could not open the font".into()),
        ],
        env: Vec::new(),
    };
    run(&scenario).unwrap_or_else(|e| panic!("{e:#}"));
}
