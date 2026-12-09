//! Blackbox UI test: Resolve in Glyph > Notes… marks the chosen note answered
//! by the newest change made since the note was written, as `note resolve
//! --by` does. Before any change, it refuses and says why: a note is not
//! answered by a change older than itself.
#![cfg(feature = "ui")]
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::Path;

use loveletter_ui_blackbox::{Platform, Scenario, Step, run};
use loveletter_ui_ids as ids;
use serde_json::{Value, json};

fn cli_ok(font: Option<&Path>, args: &[&str]) -> Value {
    loveletter_ui_blackbox::cli_ok(font, args).unwrap_or_else(|e| panic!("{e:#}"))
}

fn leak(s: String) -> &'static str {
    Box::leak(s.into_boxed_str())
}

#[test]
fn resolve_answers_a_note_with_the_change_made_after_it() {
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
    // The note is change #1; the agent's answer will be #2.
    cli_ok(
        Some(&ds),
        &["note", "add", "--glyph", "n", "--text", "arch too boxy"],
    );

    let scenario = Scenario {
        name: "notes_resolve",
        font: Some(ds.clone()),
        steps: vec![
            Step::Set(ids::EDITOR_GLYPH_FIELD, "n".into()),
            Step::OnlyOn(Platform::Linux, Box::new(Step::Press(ids::MENU_PRIMARY))),
            Step::Press(ids::MENU_NOTES),
            Step::ExpectPresent(ids::NOTES_SHEET),
            Step::Press(leak(ids::notes_row(0))),
            Step::ExpectEnabled(ids::NOTES_RESOLVE, true),
            // Nothing has changed since the note: there is nothing to
            // answer it with.
            Step::Press(ids::NOTES_RESOLVE),
            Step::ExpectValueContains(ids::NOTES_ERROR, "Nothing changed".into()),
            Step::ExpectCli(&["note", "show", "1"], "/note/status", json!("open")),
            // The agent makes the change, and Resolve takes it.
            Step::Cli(&["--actor", "agent", "glyph", "derive", "n"]),
            Step::ExpectCli(&["history", "--limit", "1"], "/cursor", json!(2)),
            Step::Press(leak(ids::notes_row(0))),
            Step::Press(ids::NOTES_RESOLVE),
            Step::ExpectCli(&["note", "show", "1"], "/note/status", json!("resolved")),
            Step::ExpectCli(&["note", "show", "1"], "/note/resolved_by", json!(2)),
            Step::ExpectValue(ids::LAST_CHANGE_LABEL, ids::note_resolved_by_line(1, 2)),
            Step::ExpectEnabled(ids::NOTES_RESOLVE, false),
            Step::Press(ids::NOTES_CLOSE),
        ],
        env: Vec::new(),
    };
    run(&scenario).unwrap_or_else(|e| panic!("{e:#}"));
}
