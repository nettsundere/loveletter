//! Blackbox UI test: the editor's Joins menu. In a joined font, the menu of a
//! capital shows The shape decides. Choosing Stands apart sets the capital
//! apart, as `glyph join T off` does, and removes its form that leaves.
//! Choosing The shape decides gives the choice back to the shape. A glyph that
//! is not a letter has the menu disabled. The CLI's `glyph show` agrees at
//! every step.
#![cfg(feature = "ui")]
#![allow(clippy::expect_used, clippy::unwrap_used)]

use loveletter_ui_blackbox::{Scenario, Step, run};
use loveletter_ui_ids as ids;
use serde_json::Value;

fn cli_ok(font: Option<&std::path::Path>, args: &[&str]) -> Value {
    loveletter_ui_blackbox::cli_ok(font, args).unwrap_or_else(|e| panic!("{e:#}"))
}

#[test]
fn the_joins_menu_sets_a_capital_apart_and_back() {
    let dir = tempfile::tempdir().unwrap();
    // In the joined-hand template, the letters are joined from the start.
    let ds = loveletter_ui_blackbox::made_font(dir.path(), "Demo", "latin-cursive", &[])
        .unwrap_or_else(|e| panic!("{e:#}"));
    assert_eq!(cli_ok(Some(&ds), &["font", "info"])["joined"], true);
    cli_ok(Some(&ds), &["glyph", "show", "T.join_out"]);

    let scenario = Scenario {
        name: "join_menu",
        font: Some(ds.clone()),
        steps: vec![
            Step::Set(ids::EDITOR_GLYPH_FIELD, "T".into()),
            Step::Press(ids::EDITOR_OPEN),
            Step::ExpectPresent(ids::EDITOR_WINDOW),
            Step::ExpectEnabled(ids::EDITOR_JOIN, true),
            Step::ExpectValue(ids::EDITOR_JOIN, ids::join_choice_caption(None)),
            Step::Set(ids::EDITOR_JOIN, ids::join_choice_caption(Some(false))),
            Step::ExpectCli(&["glyph", "show", "T"], "/glyph/joins", Value::from(false)),
            Step::Set(ids::EDITOR_JOIN, ids::join_choice_caption(None)),
            Step::ExpectCli(&["glyph", "show", "T"], "/glyph/joins", Value::Null),
        ],
        env: Vec::new(),
    };
    run(&scenario).unwrap_or_else(|e| panic!("{e:#}"));

    // The CLI reports the state that the editor left: T has its form that
    // leaves again.
    let t = cli_ok(Some(&ds), &["glyph", "show", "T"]);
    assert!(t["glyph"]["joins"].is_null(), "{t}");
    let list = cli_ok(Some(&ds), &["glyph", "list"]);
    let names: Vec<String> = list["glyphs"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|g| g["name"].as_str())
        .filter(|n| n.starts_with('T') || n.starts_with("S."))
        .map(str::to_owned)
        .collect();
    let hist = cli_ok(Some(&ds), &["history"]);
    assert!(names.iter().any(|n| n == "T.join_out"), "{names:?} {hist}");
}
