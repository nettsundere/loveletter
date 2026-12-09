//! Blackbox UI test: Reopen and Delete Note in the Notes sheet. Reopen
//! opens a resolved note again, as `note reopen` does, and Delete takes a
//! note out, as `note delete` does. Each is offered only for a note that it
//! can act on: Reopen for a resolved note, Delete for any chosen note.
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
fn reopen_and_delete_in_the_sheet_are_note_reopen_and_note_delete() {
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
    // An agent's note, answered by a change and resolved: #1, #2 and #3.
    cli_ok(
        Some(&ds),
        &["note", "add", "--glyph", "o", "--text", "rounder o"],
    );
    cli_ok(Some(&ds), &["glyph", "derive", "o"]);
    cli_ok(
        Some(&ds),
        &["note", "resolve", "1", "--by", "2", "--text", "rounded"],
    );
    let show = &["note", "show", "1"];

    let scenario = Scenario {
        name: "notes_reopen",
        font: Some(ds.clone()),
        steps: vec![
            Step::OnlyOn(Platform::Linux, Box::new(Step::Press(ids::MENU_PRIMARY))),
            Step::Press(ids::MENU_NOTES),
            Step::ExpectPresent(ids::NOTES_SHEET),
            // Nothing is chosen yet, so neither acts.
            Step::ExpectEnabled(ids::NOTES_REOPEN, false),
            Step::ExpectEnabled(ids::NOTES_DELETE, false),
            Step::Press(ids::notes_row(0).leak()),
            Step::ExpectEnabled(ids::NOTES_REOPEN, true),
            Step::Press(ids::NOTES_REOPEN),
            Step::ExpectCli(show, "/note/status", "open".into()),
            // An open note cannot be reopened; it can still be deleted.
            Step::ExpectEnabled(ids::NOTES_REOPEN, false),
            Step::ExpectEnabled(ids::NOTES_DELETE, true),
            Step::Press(ids::NOTES_DELETE),
            Step::ExpectCli(&["note", "list"], "/notes", Value::Array(Vec::new())),
            Step::ExpectValue(ids::NOTES_TABLE, ids::notes_value(&[])),
            Step::ExpectEnabled(ids::NOTES_DELETE, false),
            Step::Press(ids::NOTES_CLOSE),
            Step::ExpectGone(ids::NOTES_SHEET),
        ],
        env: Vec::new(),
    };
    run(&scenario).unwrap_or_else(|e| panic!("{e:#}"));
}
