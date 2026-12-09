//! Blackbox UI test: the editor's Apex menu. On `A` the menu shows that the
//! style's rule decides. Choosing Drawn to a point gives A an apex of its
//! own, as `glyph set-apex A --kind pointed` does, in one undo step. An
//! agent's undo gives the apex back to the style, and the menu follows.
//! As the pen draws is `--kind pen`, and As the style says is `--kind style`.
//! A glyph that no strokes draw has the menu disabled. The CLI's `glyph show`
//! agrees at every step, and at the end the menu shows what the CLI reports.
#![cfg(feature = "ui")]
#![allow(clippy::expect_used, clippy::unwrap_used)]

use loveletter_font::GlyphApex;
use loveletter_ui_blackbox::{Scenario, Step, gui_actor, run};
use loveletter_ui_ids as ids;
use serde_json::Value;

fn cli_ok(font: Option<&std::path::Path>, args: &[&str]) -> Value {
    loveletter_ui_blackbox::cli_ok(font, args).unwrap_or_else(|e| panic!("{e:#}"))
}

#[test]
fn the_apex_menu_draws_a_glyphs_apexes_its_own_way_and_back() {
    let dir = tempfile::tempdir().unwrap();
    let ds = loveletter_ui_blackbox::made_font(
        dir.path(),
        "Demo",
        "latin-basic",
        &[&["glyph", "derive", "--all"]],
    )
    .unwrap_or_else(|e| panic!("{e:#}"));
    assert!(cli_ok(Some(&ds), &["glyph", "show", "A"])["glyph"]["apex"].is_null());

    let scenario = Scenario {
        name: "apex_menu",
        font: Some(ds.clone()),
        steps: vec![
            Step::Set(ids::EDITOR_GLYPH_FIELD, "A".into()),
            Step::Press(ids::EDITOR_OPEN),
            Step::ExpectPresent(ids::EDITOR_WINDOW),
            Step::ExpectEnabled(ids::EDITOR_APEX, true),
            Step::ExpectValue(ids::EDITOR_APEX, ids::apex_choice_caption(None)),
            Step::Set(
                ids::EDITOR_APEX,
                ids::apex_choice_caption(Some(GlyphApex::Pointed)),
            ),
            Step::ExpectCli(&["glyph", "show", "A"], "/glyph/apex", "pointed".into()),
            // One undo step reverts the change, and the menu follows the agent.
            Step::CliUndoLatest,
            Step::ExpectCli(&["glyph", "show", "A"], "/glyph/apex", Value::Null),
            Step::ExpectValue(ids::EDITOR_APEX, ids::apex_choice_caption(None)),
            Step::Set(
                ids::EDITOR_APEX,
                ids::apex_choice_caption(Some(GlyphApex::Pen)),
            ),
            Step::ExpectCli(&["glyph", "show", "A"], "/glyph/apex", "pen".into()),
            Step::Set(
                ids::EDITOR_APEX,
                ids::apex_choice_caption(Some(GlyphApex::Flat)),
            ),
            Step::ExpectCli(&["glyph", "show", "A"], "/glyph/apex", "flat".into()),
            Step::ExpectValue(
                ids::EDITOR_APEX,
                ids::apex_choice_caption(Some(GlyphApex::Flat)),
            ),
            // No stroke draws the space, so there is nothing to choose.
            Step::Set(ids::EDITOR_GLYPH_FIELD, "space".into()),
            Step::Press(ids::EDITOR_OPEN),
            Step::ExpectEnabled(ids::EDITOR_APEX, false),
        ],
        env: Vec::new(),
    };
    run(&scenario).unwrap_or_else(|e| panic!("{e:#}"));

    // The CLI reports the state that the editor left: A has its own flat
    // apex, and the history records it as the editor's change.
    let a = cli_ok(Some(&ds), &["glyph", "show", "A"]);
    assert_eq!(a["glyph"]["apex"], "flat", "{a}");
    let history = cli_ok(Some(&ds), &["history", "--limit", "1"]);
    assert_eq!(history["entries"][0]["actor"], gui_actor(), "{history}");
}
