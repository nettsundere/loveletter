//! Blackbox UI test: Previous and Next in the editor step through the
//! font's glyphs in order, the same order that `glyph list` prints. They
//! work from the buttons and from the keyboard. The glyph field in the main
//! window follows, so the two never disagree.
#![cfg(feature = "ui")]
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::Path;

use loveletter_ui_blackbox::{Platform, Scenario, Step, run};
use loveletter_ui_ids as ids;

fn cli_ok(font: Option<&Path>, args: &[&str]) -> serde_json::Value {
    loveletter_ui_blackbox::cli_ok(font, args).unwrap_or_else(|e| panic!("{e:#}"))
}

#[test]
fn previous_and_next_walk_the_glyph_order_and_the_field_follows() {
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
    // The editor steps through glyphs in the order that the CLI prints.
    let names: Vec<String> = cli_ok(Some(&ds), &["glyph", "list"])["glyphs"]
        .as_array()
        .unwrap()
        .iter()
        .map(|g| g["name"].as_str().unwrap().to_owned())
        .collect();
    let at = names.iter().position(|n| n == "l").unwrap();
    let after_l = names[at + 1].clone();
    let before_l = names[at - 1].clone();
    assert_eq!(after_l, "m");
    let value_prefix = |name: &str| format!("editor:{name}:");

    let scenario = Scenario {
        name: "navigate",
        font: Some(ds.clone()),
        steps: vec![
            Step::Set(ids::EDITOR_GLYPH_FIELD, "l".into()),
            Step::Press(ids::EDITOR_OPEN),
            Step::ExpectPresent(ids::EDITOR_WINDOW),
            Step::ExpectValueContains(ids::EDITOR_VIEW, value_prefix("l")),
            // Next opens `m`, and the field shows it.
            Step::Press(ids::EDITOR_NEXT_GLYPH),
            Step::ExpectValueContains(ids::EDITOR_VIEW, value_prefix(&after_l)),
            Step::ExpectValue(ids::EDITOR_GLYPH_FIELD, after_l.clone()),
            // Previous from the keyboard: back to `l`, then one more back.
            Step::OnlyOn(Platform::MacOs, Box::new(Step::Key("primary+["))),
            Step::OnlyOn(Platform::Linux, Box::new(Step::Key("primary+page_up"))),
            Step::OnlyOn(Platform::Windows, Box::new(Step::Key("primary+page_up"))),
            Step::ExpectValueContains(ids::EDITOR_VIEW, value_prefix("l")),
            Step::ExpectValue(ids::EDITOR_GLYPH_FIELD, "l".into()),
            Step::Press(ids::EDITOR_PREV_GLYPH),
            Step::ExpectValueContains(ids::EDITOR_VIEW, value_prefix(&before_l)),
            Step::ExpectValue(ids::EDITOR_GLYPH_FIELD, before_l.clone()),
            // Next from the keyboard lands on `l` again.
            Step::OnlyOn(Platform::MacOs, Box::new(Step::Key("primary+]"))),
            Step::OnlyOn(Platform::Linux, Box::new(Step::Key("primary+page_down"))),
            Step::OnlyOn(Platform::Windows, Box::new(Step::Key("primary+page_down"))),
            Step::ExpectValueContains(ids::EDITOR_VIEW, value_prefix("l")),
            Step::ExpectValue(ids::EDITOR_GLYPH_FIELD, "l".into()),
            // When it is opened again from the main window, the editor comes
            // forward and takes the keyboard. The next key steps on from
            // there. It does not go to the main window, where the Open
            // button sits.
            Step::Set(ids::EDITOR_GLYPH_FIELD, before_l.clone()),
            Step::Press(ids::EDITOR_OPEN),
            Step::ExpectValueContains(ids::EDITOR_VIEW, value_prefix(&before_l)),
            // On Linux the app asks the window manager for the keyboard, and
            // the window manager gives it a moment later. The tree says when
            // the editor's view has it.
            Step::OnlyOn(
                Platform::Linux,
                Box::new(Step::ExpectFocused(ids::EDITOR_VIEW)),
            ),
            Step::OnlyOn(Platform::MacOs, Box::new(Step::Key("primary+]"))),
            Step::OnlyOn(Platform::Linux, Box::new(Step::Key("primary+page_down"))),
            Step::OnlyOn(Platform::Windows, Box::new(Step::Key("primary+page_down"))),
            Step::ExpectValueContains(ids::EDITOR_VIEW, value_prefix("l")),
            Step::ExpectValue(ids::EDITOR_GLYPH_FIELD, "l".into()),
        ],
        env: Vec::new(),
    };
    run(&scenario).unwrap_or_else(|e| panic!("{e:#}"));

    // Stepping through glyphs changes nothing: the font has no history.
    let history = cli_ok(Some(&ds), &["history", "--limit", "5"]);
    assert_eq!(history["entries"].as_array().unwrap().len(), 0);
}
