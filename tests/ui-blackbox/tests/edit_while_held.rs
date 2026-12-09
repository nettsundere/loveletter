//! Blackbox UI test: the window stays responsive while its own change waits
//! for another process that holds the font (an agent in the middle of a
//! save). The app hands the change to a session of its own off the main
//! thread. That session waits until the hold ends and then writes the change.
//! Meanwhile the status line says that the font is held. The window stays
//! responsive the whole time: the test reads its status line during the hold
//! and asks the CLI about the font throughout, as an agent would. The hold
//! lasts longer than the app's edit wait. Once the font is free, the change
//! still lands. The status line goes back to what it said before, and the
//! CLI reports the change.
#![cfg(feature = "ui")]
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::{Path, PathBuf};
use std::time::Duration;

use loveletter_ui_blackbox::{Platform, Scenario, Step, gui_actor, run};
use loveletter_ui_ids as ids;
use serde_json::Value;

fn cli_ok(font: Option<&Path>, args: &[&str]) -> Value {
    loveletter_ui_blackbox::cli_ok(font, args).unwrap_or_else(|e| panic!("{e:#}"))
}

fn new_font(dir: &Path) -> PathBuf {
    loveletter_ui_blackbox::made_font(dir, "Demo", "latin-basic", &[])
        .unwrap_or_else(|e| panic!("{e:#}"))
}

/// Open a menu item. On Linux the item is in the popover of the primary menu.
fn open(item: &'static str) -> [Step; 2] {
    [
        Step::OnlyOn(Platform::Linux, Box::new(Step::Press(ids::MENU_PRIMARY))),
        Step::Press(item),
    ]
}

/// How long the agent holds the font. A window that waited on its main
/// thread would stop responding for all of this time. The time is also long
/// enough for the test to read the wait on the status line. It is longer than
/// the app's own edit wait: a change queued behind the hold waits for the
/// hold to end, however long it lasts, and is never refused for having waited.
const HELD_FOR: Duration =
    loveletter_font::session::APP_EDIT_WAIT.saturating_add(Duration::from_millis(1500));

/// How soon the status line must say that the font is held. The app responds
/// to the press at once, so the text must be there when the test next reads
/// the window.
const SAID_WITHIN: Duration = Duration::from_millis(1500);

#[test]
fn the_window_answers_while_its_own_change_waits_for_a_held_font() {
    let dir = tempfile::tempdir().unwrap();
    let ds = new_font(dir.path());
    let n = loveletter_ui_blackbox::glyph_counts(&ds).unwrap();
    let counts = ids::status_line(n.total, n.placeholder, n.derived, n.designed);

    let mut steps = vec![
        Step::Set(ids::EDITOR_GLYPH_FIELD, "n".into()),
        Step::ExpectValue(ids::STATUS_LABEL, counts.clone()),
    ];
    steps.extend(open(ids::MENU_GLYPH_ADVANCE));
    steps.extend([
        Step::ExpectValueFromCli(
            ids::ADVANCE_WIDTH,
            &["glyph", "show", "n"],
            "/glyph/advance",
        ),
        Step::Set(ids::ADVANCE_WIDTH, "400".into()),
        // The agent holds the font. The person's Apply does not wait on the
        // main thread: the window says at once that the font is held, and the
        // test reads that text while the hold lasts.
        Step::HoldFontFor(HELD_FOR),
        Step::Press(ids::ADVANCE_APPLY),
        Step::ExpectValueWithin(
            ids::STATUS_LABEL,
            ids::waiting_for_another_process_line(),
            SAID_WITHIN,
        ),
        // Once the font is free, the change lands and the window follows it.
        // The sheet closes, and the status line goes back to what it said.
        Step::ExpectCli(
            &["glyph", "show", "n"],
            "/glyph/advance",
            serde_json::json!(400.0),
        ),
        Step::ExpectGone(ids::ADVANCE_SHEET),
        Step::ExpectValue(ids::STATUS_LABEL, counts),
    ]);
    let scenario = Scenario {
        name: "edit_while_held",
        font: Some(ds.clone()),
        steps,
        env: Vec::new(),
    };
    run(&scenario).unwrap_or_else(|e| panic!("{e:#}"));

    // The change is in the history under the window's own name.
    let history = cli_ok(Some(&ds), &["history", "--limit", "1"]);
    let entries = history["entries"].as_array().unwrap();
    assert_eq!(entries[0]["summary"], "set advance of n to 400");
    assert_eq!(entries[0]["actor"], gui_actor());
}
