//! Blackbox UI test: the editor shows the tracing layers that the CLI sets.
//! The CLI stores a background image and a generated foreground outline on
//! a glyph. The editor's canvas reports both as soon as it opens, so a
//! person can trace a letter against them.
#![cfg(feature = "ui")]
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::Path;

use loveletter_ui_blackbox::{Scenario, Step, run};
use loveletter_ui_ids as ids;

fn cli_ok(font: Option<&Path>, args: &[&str]) -> serde_json::Value {
    loveletter_ui_blackbox::cli_ok(font, args).unwrap_or_else(|e| panic!("{e:#}"))
}

fn leak(s: String) -> &'static str {
    Box::leak(s.into_boxed_str())
}

fn leak_args(args: Vec<&'static str>) -> &'static [&'static str] {
    Box::leak(args.into_boxed_slice())
}

#[test]
fn the_editor_shows_the_background_and_foreground_the_cli_sets() {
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
    let mut shown = cli_ok(Some(&ds), &["glyph", "show", "l"])["glyph"].clone();
    shown.as_object_mut().unwrap().remove("effective_pen");
    let glyph: loveletter_font::Glyph = serde_json::from_value(shown).unwrap();
    let sha = loveletter_render::outline_sha(&glyph);

    // A real background image (a rendered glyph) and a foreground SVG.
    let bg = dir.path().join("bg.png");
    cli_ok(
        Some(&ds),
        &[
            "render",
            "glyph",
            "o",
            "--out",
            bg.to_str().unwrap(),
            "--height",
            "120",
        ],
    );
    let fg = dir.path().join("fg.svg");
    std::fs::write(
        &fg,
        "<svg data-upm=\"1000\"><path d=\"M0 0 L100 0\"/></svg>",
    )
    .unwrap();
    let bg = leak(bg.to_str().unwrap().to_string());
    let fg = leak(fg.to_str().unwrap().to_string());

    let scenario = Scenario {
        name: "tracing",
        font: Some(ds.clone()),
        steps: vec![
            Step::Cli(leak_args(vec!["glyph", "set-background", "l", bg])),
            Step::Cli(leak_args(vec!["glyph", "set-foreground", "l", fg])),
            Step::Set(ids::EDITOR_GLYPH_FIELD, "l".into()),
            Step::Press(ids::EDITOR_OPEN),
            Step::ExpectPresent(ids::EDITOR_WINDOW),
            // The canvas reports that it shows the tracing layers that the CLI
            // just set.
            Step::ExpectValue(
                ids::EDITOR_VIEW,
                ids::editor_value_with_refs("l", &sha, true, true),
            ),
            // After both are cleared, the canvas is plain again on the next
            // reload.
            Step::Cli(&["glyph", "set-background", "l"]),
            Step::Cli(&["glyph", "set-foreground", "l"]),
            Step::ExpectValue(ids::EDITOR_VIEW, ids::editor_value("l", &sha)),
        ],
        env: Vec::new(),
    };
    run(&scenario).unwrap_or_else(|e| panic!("{e:#}"));
}
