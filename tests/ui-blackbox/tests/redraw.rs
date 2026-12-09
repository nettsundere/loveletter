//! Blackbox UI test: Font > Redraw All Glyphs redraws a font that an older
//! drawing engine left, as `font redraw` does. The status line reports how
//! many glyphs changed, and the font then records this build's engine.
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
fn redraw_all_glyphs_draws_the_font_again_as_font_redraw_does() {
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
    cli_ok(Some(&ds), &["glyph", "derive", "--all"]);
    // The font as a build from before fonts recorded their engine left it.
    let lib = dir.path().join("Demo-Regular.ufo").join("lib.plist");
    let text = std::fs::read_to_string(&lib).unwrap();
    let start = text.find("<key>draw_engine</key>").unwrap();
    let end = text[start..].find("</integer>").unwrap() + start + "</integer>".len();
    std::fs::write(&lib, format!("{}{}", &text[..start], &text[end..])).unwrap();
    let engine = cli_ok(None, &["version"])["draw_engine"].clone();
    let steps = vec![
        Step::OnlyOn(Platform::Linux, Box::new(Step::Press(ids::MENU_PRIMARY))),
        Step::Press(ids::MENU_REDRAW_FONT),
        Step::ExpectValueContains(ids::STATUS_LABEL, "glyph".into()),
        Step::ExpectCli(&["font", "info"], "/draw_engine", engine),
    ];
    let scenario = Scenario {
        name: "redraw",
        font: Some(ds),
        steps,
        env: Vec::new(),
    };
    run(&scenario).unwrap_or_else(|e| panic!("{e:#}"));
}
