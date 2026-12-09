//! Blackbox UI test: Glyph > Notes… is how a person steers an agent. A note
//! written in the app is what `loveletter note list` reads. An agent answers
//! it with a change and resolves it from the CLI, and the open list then
//! names that change. Undo That Change takes back exactly that change, with
//! the resolution on top of it, so the note is open again. The app reads the
//! name of that change from the history off the main thread, because the
//! history of a long-lived font can reach a gigabyte. Opened again, the
//! sheet responds at once, and its list then fills in with the name that
//! `loveletter history` reports.
#![cfg(feature = "ui")]
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::Path;

use loveletter_ui_blackbox::{Platform, Scenario, Step, run};
use loveletter_ui_ids as ids;
use serde_json::Value;

fn cli_ok(font: Option<&Path>, args: &[&str]) -> Value {
    loveletter_ui_blackbox::cli_ok(font, args).unwrap_or_else(|e| panic!("{e:#}"))
}

fn leak(s: String) -> &'static str {
    Box::leak(s.into_boxed_str())
}

/// The list as the sheet shows it with the one note, written by `author`.
fn open_list(author: &str) -> String {
    ids::notes_value(&[ids::note_open_line(
        1,
        &ids::note_target_glyph("n"),
        "arch too boxy",
        author,
    )])
}

fn resolved_list(author: &str) -> String {
    ids::notes_value(&[ids::note_resolved_line(
        1,
        2,
        Some("derive glyph n"),
        &ids::note_target_glyph("n"),
        "arch too boxy",
        author,
        Some("rounded the shoulder"),
    )])
}

#[test]
fn a_note_from_the_app_is_answered_from_the_cli_and_its_change_undone_by_name() {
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
    // A new font has no history: the app's note is #1, the agent's
    // answer #2 and its resolution #3.
    assert_eq!(cli_ok(Some(&ds), &["history"])["cursor"], 0);

    // The app writes its notes under its own name.
    let actor = match Platform::current() {
        Platform::MacOs => loveletter_font::join_marks::MACOS_APP,
        Platform::Linux => loveletter_font::join_marks::LINUX_APP,
        Platform::Windows => loveletter_font::join_marks::WINDOWS_APP,
    };
    let scenario = Scenario {
        name: "notes",
        font: Some(ds.clone()),
        steps: vec![
            Step::Set(ids::EDITOR_GLYPH_FIELD, "n".into()),
            Step::OnlyOn(Platform::Linux, Box::new(Step::Press(ids::MENU_PRIMARY))),
            Step::Press(ids::MENU_NOTES),
            Step::ExpectPresent(ids::NOTES_SHEET),
            Step::ExpectValue(ids::NOTES_TABLE, ids::notes_value(&[])),
            // The person writes the note about the glyph named in the window.
            Step::Set(ids::NOTES_TEXT, "arch too boxy".into()),
            Step::Press(ids::NOTES_ADD),
            Step::ExpectCli(&["note", "show", "1"], "/note/text", "arch too boxy".into()),
            Step::ExpectCli(&["note", "show", "1"], "/note/target/kind", "glyph".into()),
            Step::ExpectCli(&["note", "show", "1"], "/note/target/glyph", "n".into()),
            Step::ExpectValue(ids::NOTES_TABLE, open_list(actor)),
            // An agent answers it with a change and names that change.
            Step::Cli(&["--actor", "designer", "glyph", "derive", "n"]),
            Step::Cli(&[
                "--actor",
                "designer",
                "note",
                "resolve",
                "1",
                "--by",
                "2",
                "--text",
                "rounded the shoulder",
            ]),
            Step::ExpectValue(ids::NOTES_TABLE, resolved_list(actor)),
            // Opened again, the sheet responds while it reads the change's
            // name, and the list then quotes what the CLI's history reports.
            Step::Press(ids::NOTES_CLOSE),
            Step::ExpectGone(ids::NOTES_SHEET),
            Step::OnlyOn(Platform::Linux, Box::new(Step::Press(ids::MENU_PRIMARY))),
            Step::Press(ids::MENU_NOTES),
            Step::ExpectPresent(ids::NOTES_SHEET),
            Step::Set(ids::NOTES_TEXT, "the bowl next".into()),
            Step::ExpectValue(ids::NOTES_TEXT, "the bowl next".into()),
            Step::Set(ids::NOTES_TEXT, String::new()),
            Step::AwaitValue(ids::NOTES_TABLE, resolved_list(actor)),
            Step::ExpectCli(
                &["history", "--limit", "2"],
                "/entries/1/id",
                Value::from(2),
            ),
            Step::ExpectCli(
                &["history", "--limit", "2"],
                "/entries/1/summary",
                "derive glyph n".into(),
            ),
            // Choosing the note opens its glyph; its change can be undone.
            Step::Press(leak(ids::notes_row(0))),
            Step::OnlyOn(
                Platform::MacOs,
                Box::new(Step::ExpectPresent(ids::EDITOR_WINDOW)),
            ),
            Step::OnlyOn(
                Platform::Linux,
                Box::new(Step::ExpectPresent(ids::EDITOR_WINDOW)),
            ),
            Step::OnlyOn(
                Platform::MacOs,
                Box::new(Step::ExpectValueContains(
                    ids::EDITOR_VIEW,
                    "editor:n:".into(),
                )),
            ),
            Step::OnlyOn(
                Platform::Linux,
                Box::new(Step::ExpectValueContains(
                    ids::EDITOR_VIEW,
                    "editor:n:".into(),
                )),
            ),
            // The Windows app has no editor yet (item 344): the row puts
            // its glyph in the field, where the Glyph menu acts on it.
            Step::OnlyOn(
                Platform::Windows,
                Box::new(Step::ExpectValue(ids::EDITOR_GLYPH_FIELD, "n".into())),
            ),
            Step::ExpectEnabled(ids::NOTES_UNDO_CHANGE, true),
            Step::Press(ids::NOTES_UNDO_CHANGE),
            // Exactly #3 and #2 are undone: the note is open, n is a
            // placeholder again, and the app's own note (#1) stays.
            Step::ExpectCli(&["history"], "/cursor", Value::from(1)),
            Step::ExpectCli(&["note", "show", "1"], "/note/status", "open".into()),
            Step::ExpectCli(
                &["glyph", "show", "n"],
                "/glyph/status",
                "placeholder".into(),
            ),
            Step::Press(ids::NOTES_CLOSE),
        ],
        env: Vec::new(),
    };
    run(&scenario).unwrap_or_else(|e| panic!("{e:#}"));

    // What the app showed last is what the CLI reports.
    let notes = cli_ok(Some(&ds), &["note", "list", "--open"]);
    assert_eq!(notes["notes"].as_array().unwrap().len(), 1);
}
