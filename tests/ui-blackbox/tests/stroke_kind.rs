//! Blackbox UI test: the editor's Stroke menu. 永's right-hand 撇 is drawn
//! as a plain stem, so pressing one of its points shows the stroke as Stem.
//! Choosing 撇 gives the stroke that Han kind, as `glyph set-role` does. The
//! CLI then reports the role and the point that the kind draws at the
//! stroke's end. The End line shows that the kind drew that point. With
//! nothing selected, there is nothing to set.
#![cfg(feature = "ui")]
#![allow(clippy::expect_used, clippy::unwrap_used)]

use loveletter_ui_blackbox::{Scenario, Step, run};
use loveletter_ui_ids as ids;
use serde_json::{Value, json};

fn cli_ok(font: Option<&std::path::Path>, args: &[&str]) -> Value {
    loveletter_ui_blackbox::cli_ok(font, args).unwrap_or_else(|e| panic!("{e:#}"))
}

fn leak(s: String) -> &'static str {
    Box::leak(s.into_boxed_str())
}

fn caption(role: &str) -> String {
    let role = loveletter_font::StrokeRole::parse(role).expect("a role");
    ids::stroke_role_caption(role.word())
}

#[test]
fn the_stroke_menu_gives_a_stroke_its_han_kind() {
    let dir = tempfile::tempdir().unwrap();
    cli_ok(
        None,
        &[
            "font",
            "new",
            dir.path().to_str().unwrap(),
            "--family",
            "Han",
            "--template",
            "cjk-basic",
        ],
    );
    let ds = dir.path().join("Han.designspace");
    // cjk-basic draws 永 (a part that the block is built on). The test draws
    // it again here with its right-hand 撇 as a plain stem.
    let strokes = json!([
        {"id": "dian", "role": "dian", "skeleton": "M 450 840 L 540 750"},
        {"id": "hengzhegou", "role": "gou", "skeleton": "M 300 650 L 540 650 L 540 40 L 430 120"},
        {"id": "hengpie", "role": "pie", "skeleton": "M 150 470 L 380 470 L 120 140"},
        {"id": "pie", "role": "stem", "skeleton": "M 830 650 L 600 470"},
        {"id": "na", "role": "na", "skeleton": "M 600 500 L 920 70"},
    ]);
    cli_ok(
        Some(&ds),
        &[
            "glyph",
            "set-skeleton",
            "uni6C38",
            "--strokes",
            &strokes.to_string(),
        ],
    );

    let scenario = Scenario {
        name: "stroke_kind",
        font: Some(ds.clone()),
        steps: vec![
            Step::Set(ids::EDITOR_GLYPH_FIELD, "uni6C38".into()),
            Step::Press(ids::EDITOR_OPEN),
            Step::ExpectPresent(ids::EDITOR_WINDOW),
            // Nothing is selected, so the menu has no stroke to describe.
            Step::ExpectEnabled(ids::EDITOR_STROKE_ROLE, false),
            // The plain stem the 撇 was drawn as.
            Step::Press(leak(ids::handle_id("pie", 0))),
            Step::ExpectEnabled(ids::EDITOR_STROKE_ROLE, true),
            Step::ExpectValue(ids::EDITOR_STROKE_ROLE, caption("stem")),
            // 撇: the kind, set on the stroke as `glyph set-role` sets it.
            Step::Set(ids::EDITOR_STROKE_ROLE, caption("pie")),
            Step::ExpectCli(
                &["glyph", "show", "uni6C38"],
                "/glyph/strokes/3/role",
                Value::from("pie"),
            ),
            // The stroke's end is now the kind's point, and the End line
            // shows that.
            Step::ExpectCli(
                &["glyph", "show", "uni6C38"],
                "/terminals/3/end/from",
                Value::from("kind"),
            ),
            Step::Press(leak(ids::handle_id("pie", 1))),
            Step::ExpectValue(ids::EDITOR_STROKE_ROLE, caption("pie")),
            Step::ExpectValue(
                ids::EDITOR_END_SOURCE,
                ids::end_source_line(Some(("Butt", "kind", None))),
            ),
            // The 捺 beside it shows its own kind.
            Step::Press(leak(ids::handle_id("na", 0))),
            Step::ExpectValue(ids::EDITOR_STROKE_ROLE, caption("na")),
        ],
        env: Vec::new(),
    };
    run(&scenario).unwrap_or_else(|e| panic!("{e:#}"));

    // The CLI reports the state that the editor left: one stroke changed its
    // kind, and every other stroke kept its own.
    let shown = cli_ok(Some(&ds), &["glyph", "show", "uni6C38"]);
    let roles: Vec<&str> = shown["glyph"]["strokes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["role"].as_str().unwrap())
        .collect();
    assert_eq!(roles, ["dian", "gou", "pie", "pie", "na"], "{shown}");
}
