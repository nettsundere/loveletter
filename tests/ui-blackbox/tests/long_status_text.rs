//! Blackbox UI test: a long text in the status line does not widen the
//! window. An agent adds a glyph whose name is longer than the window is
//! wide, so the last-change line gets a text that cannot fit. The window is
//! then as wide as it was. The three texts of the status line lie inside
//! the window, and none covers another. The last-change line still holds
//! the whole text for a screen reader, as `loveletter history` reports it.
//!
//! The second scenario puts the long text into the status at the left: a
//! refusal that names a glyph of 600 characters. The Windows app once gave
//! that text the row's width from code, the row grew by the gap beside the
//! text, and the code gave the text the new width, until Windows stopped
//! laying the window out ("Layout cycle detected"). The window then showed
//! no new text and opened no menu. So the scenario goes on after the
//! refusal: the window shows the next change, and Quit is in its menu.
#![cfg(feature = "ui")]
#![allow(clippy::expect_used, clippy::unwrap_used)]

use loveletter_ui_blackbox::{Platform, Scenario, Step, run};
use loveletter_ui_ids as ids;

/// A glyph name of 140 characters. With the words before it, the
/// last-change line is over a thousand pixels long in each app's font, and
/// the windows open narrower than that.
const LONG: &str = "a_glyph_with_a_name_long_enough_to_fill_the_status_line_of_a_window_that_is_as_wide_as_a_screen_and_then_some_more_of_it_past_its_right_edge";

/// The texts of the status line.
const STATUS_TEXTS: &[&str] = &[ids::STATUS_LABEL, ids::SCORE_LABEL, ids::LAST_CHANGE_LABEL];

#[test]
fn a_long_status_text_does_not_widen_the_window() {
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
    let whole = ids::last_change_line("cli", &format!("add glyph {LONG}"));

    let steps = vec![
        Step::ExpectPresent(ids::WINDOW_MAIN),
        Step::ExpectLaidOut(ids::WINDOW_MAIN, STATUS_TEXTS),
        Step::ExpectWidthKept(
            ids::WINDOW_MAIN,
            vec![
                Step::Cli(&["glyph", "new", LONG]),
                // The whole text, whatever the window shows of it.
                Step::ExpectValue(ids::LAST_CHANGE_LABEL, whole),
                Step::ExpectLaidOut(ids::WINDOW_MAIN, STATUS_TEXTS),
            ],
        ),
        // The same line as the history's newest change.
        Step::ExpectLastChangeFromHistory,
    ];
    run(&Scenario {
        name: "long_status_text",
        font: Some(ds),
        steps,
        env: Vec::new(),
    })
    .unwrap_or_else(|e| panic!("{e:#}"));
}

#[test]
fn a_status_many_times_wider_than_the_window_leaves_the_window_answering() {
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
    // The font has no glyph of this name, so Delete Glyph refuses, and the
    // refusal names the glyph. The text is several thousand pixels long.
    let missing = "no_such_glyph_".repeat(43);
    let refusal = format!("glyph `{missing}` does not exist");

    let steps = vec![
        Step::ExpectPresent(ids::WINDOW_MAIN),
        Step::ExpectWidthKept(
            ids::WINDOW_MAIN,
            vec![
                Step::Set(ids::EDITOR_GLYPH_FIELD, missing),
                Step::OnlyOn(Platform::Linux, Box::new(Step::Press(ids::MENU_PRIMARY))),
                Step::Press(ids::MENU_GLYPH_DELETE),
                // The whole refusal, whatever the window shows of it.
                Step::ExpectValueContains(ids::STATUS_LABEL, refusal),
                Step::ExpectLaidOut(ids::WINDOW_MAIN, STATUS_TEXTS),
            ],
        ),
        // The window goes on showing what happens to the font.
        Step::Cli(&["glyph", "new", "after_the_refusal"]),
        Step::ExpectLastChangeFromHistory,
        Step::ExpectLaidOut(ids::WINDOW_MAIN, STATUS_TEXTS),
    ];
    // The run ends with Quit from the app's own menu, which a window that
    // has stopped laying itself out cannot open.
    run(&Scenario {
        name: "status_wider_than_the_window",
        font: Some(ds),
        steps,
        env: Vec::new(),
    })
    .unwrap_or_else(|e| panic!("{e:#}"));
}
