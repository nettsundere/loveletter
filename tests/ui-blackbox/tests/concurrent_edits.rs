//! Blackbox UI test: a person has a glyph open in the editor while an agent
//! edits the font from the CLI.
//!
//! The agent's commands never wait for the window. They run with
//! `--wait 0`, so a held font would make them fail at once. The window shows
//! each change within a second. When the person makes a change while an
//! agent is in the middle of a save, the change waits instead of failing.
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

/// Open a menu item. On Linux the item is in the primary menu's popover.
fn open(item: &'static str) -> [Step; 2] {
    [
        Step::OnlyOn(Platform::Linux, Box::new(Step::Press(ids::MENU_PRIMARY))),
        Step::Press(item),
    ]
}

/// How soon the window must show an agent's change. The window checks every
/// half second, so it must show the change by its second check at the latest.
const SHOWN_WITHIN: Duration = Duration::from_millis(1500);

#[test]
fn an_agents_edits_land_at_once_and_show_within_a_second_while_the_editor_is_open() {
    let dir = tempfile::tempdir().unwrap();
    let ds = new_font(dir.path());
    let mut steps = vec![
        Step::Set(ids::EDITOR_GLYPH_FIELD, "n".into()),
        Step::Press(ids::EDITOR_OPEN),
        Step::ExpectPresent(ids::EDITOR_WINDOW),
        Step::ExpectValue(ids::LAST_CHANGE_LABEL, String::new()),
        Step::Cli(&[
            "--wait",
            "0",
            "glyph",
            "set-advance",
            "n",
            "--advance",
            "380",
        ]),
        Step::ExpectValueWithin(
            ids::LAST_CHANGE_LABEL,
            ids::last_change_line("cli", "set advance of n to 380"),
            SHOWN_WITHIN,
        ),
        // Another change right after the first also lands at once.
        Step::Cli(&[
            "--wait",
            "0",
            "glyph",
            "set-advance",
            "o",
            "--advance",
            "390",
        ]),
        Step::ExpectValueWithin(
            ids::LAST_CHANGE_LABEL,
            ids::last_change_line("cli", "set advance of o to 390"),
            SHOWN_WITHIN,
        ),
    ];
    // The window shows the font as the agent left it.
    steps.extend(open(ids::MENU_GLYPH_ADVANCE));
    steps.push(Step::ExpectValue(ids::ADVANCE_WIDTH, "380".into()));
    // The person makes a change while an agent holds the font in the middle
    // of a save. The window waits until the hold ends, and the change lands.
    steps.push(Step::Set(ids::ADVANCE_WIDTH, "400".into()));
    steps.push(Step::HoldFontFor(Duration::from_millis(1200)));
    steps.push(Step::Press(ids::ADVANCE_APPLY));
    steps.push(Step::ExpectCli(
        &["glyph", "show", "n"],
        "/glyph/advance",
        serde_json::json!(400.0),
    ));
    let scenario = Scenario {
        name: "concurrent_edits",
        font: Some(ds.clone()),
        steps,
        env: Vec::new(),
    };
    run(&scenario).unwrap_or_else(|e| panic!("{e:#}"));

    // Every change is in the history, in order, under the name of whoever
    // made it.
    let history = cli_ok(Some(&ds), &["history", "--limit", "3"]);
    let entries = history["entries"].as_array().unwrap();
    assert_eq!(entries[0]["summary"], "set advance of n to 400");
    assert_eq!(entries[0]["actor"], gui_actor());
    assert_eq!(entries[1]["summary"], "set advance of o to 390");
    assert_eq!(entries[1]["actor"], "cli");
    assert_eq!(entries[2]["summary"], "set advance of n to 380");
    assert_eq!(entries[2]["actor"], "cli");
}
