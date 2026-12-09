//! Blackbox UI test: Glyph > Draw Left Form gives a Han part a left form that
//! it draws from the part's own strokes, as `glyph draw-left-form` does. The
//! menu offers it for a part with no left form (虫), not for one that has one
//! (木). The status row names the form. The app then composes a character with
//! the part on its left (虹) again with the new form, and gets the same
//! placements that the CLI gives a twin font.
#![cfg(feature = "ui")]
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::{Path, PathBuf};

use loveletter_ui_blackbox::{Platform, Scenario, Step, run};
use loveletter_ui_ids as ids;
use serde_json::{Value, json};

fn cli_ok(font: Option<&Path>, args: &[&str]) -> Value {
    loveletter_ui_blackbox::cli_ok(font, args).unwrap_or_else(|e| panic!("{e:#}"))
}

fn han_font(dir: &Path) -> PathBuf {
    let ds = loveletter_ui_blackbox::made_font(dir, "Han", "cjk-basic", &[])
        .unwrap_or_else(|e| panic!("{e:#}"));
    cli_ok(
        Some(&ds),
        &["glyph", "compose", "uni8679", "--ids", "⿰虫工"],
    );
    ds
}

fn open_menu_on_linux() -> Step {
    Step::OnlyOn(Platform::Linux, Box::new(Step::Press(ids::MENU_PRIMARY)))
}

#[test]
fn draw_left_form_gives_a_part_its_left_form_as_the_cli_does() {
    let dir = tempfile::tempdir().unwrap();
    let ds = han_font(dir.path());
    // The CLI first draws the form in the twin.
    let twin_dir = tempfile::tempdir().unwrap();
    let twin = han_font(twin_dir.path());
    let drawn: loveletter_font::reduced_forms::DrawnForms = {
        let r = cli_ok(Some(&twin), &["glyph", "draw-left-form", "uni866B"]);
        let forms = serde_json::from_value(r["forms"].clone()).unwrap();
        loveletter_font::reduced_forms::DrawnForms { forms, op: None }
    };
    let placed = cli_ok(Some(&twin), &["glyph", "show", "uni8679"])["glyph"]["components"].clone();

    let steps = vec![
        // 木 has its left form in the template: nothing to draw.
        Step::Set(ids::EDITOR_GLYPH_FIELD, "uni6728".into()),
        open_menu_on_linux(),
        Step::ExpectEnabled(ids::MENU_GLYPH_LEFT_FORM, false),
        Step::OnlyOn(Platform::Linux, Box::new(Step::Press(ids::MENU_PRIMARY))),
        Step::Set(ids::EDITOR_GLYPH_FIELD, "uni866B".into()),
        open_menu_on_linux(),
        Step::ExpectEnabled(ids::MENU_GLYPH_LEFT_FORM, true),
        Step::Press(ids::MENU_GLYPH_LEFT_FORM),
        Step::ExpectValue(ids::STATUS_LABEL, ids::left_form_line(&drawn)),
        Step::ExpectCli(
            &["glyph", "show", "uni866B.left"],
            "/glyph/position_form",
            json!({"of": "uni866B", "position": "left"}),
        ),
        Step::ExpectCli(&["glyph", "show", "uni8679"], "/glyph/components", placed),
        // Drawn now: no longer offered.
        open_menu_on_linux(),
        Step::ExpectEnabled(ids::MENU_GLYPH_LEFT_FORM, false),
        Step::OnlyOn(Platform::Linux, Box::new(Step::Press(ids::MENU_PRIMARY))),
    ];
    let scenario = Scenario {
        name: "left_form",
        font: Some(ds),
        steps,
        env: Vec::new(),
    };
    run(&scenario).unwrap_or_else(|e| panic!("{e:#}"));
}
