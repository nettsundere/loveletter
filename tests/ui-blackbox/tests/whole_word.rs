//! Blackbox UI test: Set Ligature applies the editor's "Whole word only", as
//! `glyph set-ligature --whole-word` does. The box shows what the glyph has
//! when the editor opens on it, and clearing it puts the ligature back in
//! `liga`. The accessibility tree does not show where the ligature
//! substitutes; the CLI's `shape` and `layout` test covers that.
#![cfg(feature = "ui")]
#![allow(clippy::expect_used, clippy::unwrap_used)]

use loveletter_ui_blackbox::{Scenario, Step, run};
use loveletter_ui_ids as ids;
use serde_json::Value;

fn cli_ok(font: Option<&std::path::Path>, args: &[&str]) -> Value {
    loveletter_ui_blackbox::cli_ok(font, args).unwrap_or_else(|e| panic!("{e:#}"))
}

#[test]
fn whole_word_only_goes_in_with_the_ligature_and_the_cli_agrees() {
    let dir = tempfile::tempdir().unwrap();
    cli_ok(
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
    );
    let ds = dir.path().join("Demo.designspace");

    let scenario = Scenario {
        name: "whole_word",
        font: Some(ds.clone()),
        steps: vec![
            Step::Set(ids::EDITOR_GLYPH_FIELD, "f_i".into()),
            Step::Press(ids::EDITOR_OPEN),
            Step::ExpectPresent(ids::EDITOR_WINDOW),
            // Ticked and set: the ligature substitutes only as a word.
            Step::Press(ids::EDITOR_LIGATURE_WHOLE_WORD),
            Step::Press(ids::EDITOR_LIGATURE_APPLY),
            Step::ExpectCli(
                &["glyph", "show", "f_i"],
                "/glyph/ligature_kind",
                Value::from("whole_word"),
            ),
            Step::ExpectCli(
                &["glyph", "show", "f_i"],
                "/glyph/ligature_of",
                serde_json::json!(["f", "i"]),
            ),
            // An agent clears the flag, and the open editor updates. Setting
            // the ligature again from the editor keeps it in `liga`.
            Step::Cli(&["glyph", "set-ligature", "f_i", "--of", "f,i"]),
            // The app has reloaded, so the box shows what the glyph has now.
            Step::ExpectValue(
                ids::LAST_CHANGE_LABEL,
                ids::last_change_line("cli", "f_i is the ligature of f i"),
            ),
            Step::ExpectCli(
                &["glyph", "show", "f_i"],
                "/glyph/ligature_kind",
                Value::from("liga"),
            ),
            Step::Press(ids::EDITOR_LIGATURE_APPLY),
            Step::ExpectCli(
                &["glyph", "show", "f_i"],
                "/glyph/ligature_kind",
                Value::from("liga"),
            ),
        ],
        env: Vec::new(),
    };
    run(&scenario).unwrap_or_else(|e| panic!("{e:#}"));

    // What the editor set is what the CLI reports.
    let shown = cli_ok(Some(&ds), &["glyph", "show", "f_i"]);
    assert_eq!(shown["glyph"]["ligature_of"], serde_json::json!(["f", "i"]));
}
