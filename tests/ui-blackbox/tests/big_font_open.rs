//! Blackbox UI test: the window stays responsive while it opens a font of
//! 21,000 glyphs. The code that builds the grid order, the cell scenes and
//! the score must never walk every glyph on the main thread. The status line
//! then paints, and the grid starts to fill within a few seconds of launch,
//! not minutes.
#![cfg(feature = "ui")]
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::Path;
use std::time::Duration;

use loveletter_ui_blackbox::{Scenario, Step, glyph_counts, made_font, run};
use loveletter_ui_ids as ids;

fn cli_ok(font: Option<&Path>, args: &[&str]) -> serde_json::Value {
    loveletter_ui_blackbox::cli_ok(font, args).unwrap_or_else(|e| panic!("{e:#}"))
}

fn leak(s: String) -> &'static str {
    Box::leak(s.into_boxed_str())
}

/// The number of glyphs in the scenario font after empty placeholders fill
/// it up. The owner's Sea of Love has 21,876. A font of the same scale
/// catches the same regression, without the hours that the Han composition
/// takes in a debug build.
const TARGET: usize = 21_000;

/// A font of `TARGET` glyphs, mostly real ink. It holds the base templates,
/// every precomposed Hangul syllable (11,172 drawn from their jamo) and the
/// old-Hangul blocks. Empty placeholders in the Private Use Area fill it up
/// to the target. The test makes the base once per CLI build and copies it;
/// only the placeholders are added to the copy.
fn big_font(dir: &Path) -> std::path::PathBuf {
    let ds = made_font(
        dir,
        "Big",
        "none",
        &[
            &["font", "add-template", "latin-basic"],
            &["font", "add-template", "cyrillic-basic"],
            &["font", "add-template", "greek-basic"],
            &["font", "add-template", "cjk-basic"],
            &["font", "add-template", "hangul-basic"],
            &["font", "compose", "--hangul", "all"],
            &["font", "compose", "--hangul", "old"],
        ],
    )
    .unwrap_or_else(|e| panic!("{e:#}"));
    let base = glyph_counts(&ds).unwrap_or_else(|e| panic!("{e:#}")).total;
    assert!(base < TARGET, "the base font already holds {base} glyphs");
    // Empty placeholders in the Private Use Area, added in one batch. The grid
    // and its order see 21,000 glyphs, whatever each one draws.
    let ops: Vec<serde_json::Value> = (0..(TARGET - base))
        .map(|i| {
            serde_json::json!({
                "op": "add_glyph",
                "name": format!("uni{:04X}", 0xE000 + i),
                "unicodes": [char::from_u32(0xE000 + i as u32).unwrap()],
                "advance": 500.0,
            })
        })
        .collect();
    let ops_path = dir.join("topup.json");
    std::fs::write(&ops_path, serde_json::to_string(&ops).unwrap())
        .unwrap_or_else(|e| panic!("write {}: {e}", ops_path.display()));
    let ops_arg = format!("@{}", ops_path.display());
    cli_ok(
        Some(&ds),
        &[
            "batch",
            "--ops",
            &ops_arg,
            "--keep-existing",
            "--label",
            "top up to 21000",
        ],
    );
    ds
}

#[test]
fn a_big_font_opens_with_the_window_answering() {
    let dir = tempfile::tempdir().unwrap();
    let ds = big_font(dir.path());
    let counts = glyph_counts(&ds).unwrap_or_else(|e| panic!("{e:#}"));
    assert_eq!(counts.total, TARGET, "{counts:?}");
    let status = ids::status_line(
        counts.total,
        counts.placeholder,
        counts.derived,
        counts.designed,
    );

    let scenario = Scenario {
        name: "big_font_open",
        font: Some(ds.clone()),
        steps: vec![
            // The status line paints within a few seconds of launch; a main
            // thread that walks all 21,000 glyphs would miss this limit.
            Step::ExpectValueWithin(ids::STATUS_LABEL, status, Duration::from_secs(5)),
            Step::ExpectPresent(ids::GLYPH_LIST),
            // The grid starts to fill: the app draws the cell of the first
            // glyph. It builds the scene of that cell only now, when the grid
            // asks for the cells on screen.
            Step::ExpectInGrid(leak(ids::glyph_cell("A"))),
        ],
        env: Vec::new(),
    };
    run(&scenario).unwrap_or_else(|e| panic!("{e:#}"));
}
