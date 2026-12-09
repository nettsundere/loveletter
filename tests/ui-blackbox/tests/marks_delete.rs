//! Blackbox UI test: Delete Mark in Font > Marks… deletes a mark as `font
//! mark delete` does. It is offered only for a mark that no glyph places,
//! which is the only kind that the command deletes: a mark that a glyph
//! places keeps the button greyed out.
#![cfg(feature = "ui")]
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::Path;

use loveletter_ui_blackbox::{Platform, Scenario, Step, run};
use loveletter_ui_ids as ids;
use serde_json::{Value, json};

fn cli_ok(font: Option<&Path>, args: &[&str]) -> Value {
    loveletter_ui_blackbox::cli_ok(font, args).unwrap_or_else(|e| panic!("{e:#}"))
}

#[test]
fn a_mark_that_no_glyph_places_is_deleted_as_the_cli_deletes_it() {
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
    let circle = r#"{"kind":"circle","cx":0,"cy":0,"r":40}"#;
    // `dot` is placed nowhere; `ring` is placed in n.
    cli_ok(
        Some(&ds),
        &["font", "mark", "set", "dot", "--shape", circle],
    );
    cli_ok(
        Some(&ds),
        &["font", "mark", "set", "ring", "--shape", circle],
    );
    cli_ok(
        Some(&ds),
        &["glyph", "place-mark", "n", "ring", "--at", "250,600"],
    );

    let scenario = Scenario {
        name: "marks_delete",
        font: Some(ds.clone()),
        steps: vec![
            Step::OnlyOn(Platform::Linux, Box::new(Step::Press(ids::MENU_PRIMARY))),
            Step::Press(ids::MENU_FONT_MARKS),
            Step::ExpectPresent(ids::MARKS_SHEET),
            // A mark that a glyph places cannot go.
            Step::Set(ids::MARKS_MARK, "ring".into()),
            Step::ExpectValue(ids::MARKS_USED, ids::mark_used_in(&["n".to_owned()])),
            Step::ExpectEnabled(ids::MARKS_DELETE, false),
            // One that no glyph places can.
            Step::Set(ids::MARKS_MARK, "dot".into()),
            Step::ExpectEnabled(ids::MARKS_DELETE, true),
            Step::Press(ids::MARKS_DELETE),
            Step::ExpectGone(ids::MARKS_SHEET),
            Step::ExpectValue(ids::LAST_CHANGE_LABEL, ids::mark_deleted_line("dot")),
            Step::ExpectCli(&["font", "mark", "list"], "/marks/0/name", json!("ring")),
            // Cancel leaves the marks as they are.
            Step::OnlyOn(Platform::Linux, Box::new(Step::Press(ids::MENU_PRIMARY))),
            Step::Press(ids::MENU_FONT_MARKS),
            Step::ExpectPresent(ids::MARKS_SHEET),
            Step::Set(ids::MARKS_MARK, "ring".into()),
            Step::Press(ids::MARKS_CANCEL),
            Step::ExpectGone(ids::MARKS_SHEET),
            Step::ExpectCli(&["font", "mark", "list"], "/marks/0/name", json!("ring")),
        ],
        env: Vec::new(),
    };
    run(&scenario).unwrap_or_else(|e| panic!("{e:#}"));
    let marks = cli_ok(Some(&ds), &["font", "mark", "list"]);
    assert_eq!(marks["marks"].as_array().unwrap().len(), 1, "{marks}");
}
