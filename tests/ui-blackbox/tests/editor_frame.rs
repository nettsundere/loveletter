//! Blackbox UI test: the editor canvas frames a glyph to the line band and
//! all its ink, so a mark placed above the ascender opens in view. While the
//! glyph stays open, the frame only grows, so an edit never moves the drawing
//! under the pointer. When an agent removes a mark, the view stays as it
//! was. Zoom to Fit frames the drawing again, back to the band.
#![cfg(feature = "ui")]
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::Path;

use loveletter_ui_blackbox::{Scenario, Step, run};
use loveletter_ui_ids as ids;
use serde_json::Value;

fn cli_ok(font: Option<&Path>, args: &[&str]) -> Value {
    loveletter_ui_blackbox::cli_ok(font, args).unwrap_or_else(|e| panic!("{e:#}"))
}

/// The glyph's outline hash as the CLI reports it, and its advance.
fn drawn(ds: &Path, name: &str) -> (String, f64) {
    let mut shown = cli_ok(Some(ds), &["glyph", "show", name])["glyph"].clone();
    shown.as_object_mut().unwrap().remove("effective_pen");
    let glyph: loveletter_font::Glyph = serde_json::from_value(shown).unwrap();
    (loveletter_render::outline_sha(&glyph), glyph.advance)
}

#[test]
fn a_mark_above_the_ascender_opens_in_view_and_the_frame_holds_while_editing() {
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
    let metrics = cli_ok(Some(&ds), &["font", "info"])["metrics"].clone();
    let (ascender, descender) = (
        metrics["ascender"].as_f64().unwrap(),
        metrics["descender"].as_f64().unwrap(),
    );
    let (plain, advance) = drawn(&ds, "n");
    // A dot of radius 20 placed at 900: its top is at 920, above the
    // ascender.
    cli_ok(
        Some(&ds),
        &[
            "font",
            "mark",
            "set",
            "dot",
            "--shape",
            r#"{"kind":"circle","cx":0,"cy":0,"r":20}"#,
        ],
    );
    cli_ok(
        Some(&ds),
        &["glyph", "place-mark", "n", "dot", "--at", "100,900"],
    );
    assert!(ascender < 920.0);
    let (marked, _) = drawn(&ds, "n");
    let band = [0.0, descender, advance, ascender];
    let grown = ids::editor_frame_suffix([0.0, descender, advance, 920.0], band);

    let scenario = Scenario {
        name: "editor_frame",
        font: Some(ds.clone()),
        steps: vec![
            Step::Set(ids::EDITOR_GLYPH_FIELD, "n".into()),
            Step::Press(ids::EDITOR_OPEN),
            Step::ExpectPresent(ids::EDITOR_WINDOW),
            // Opened framed to the band and the dot above it.
            Step::ExpectValue(
                ids::EDITOR_VIEW,
                format!("{}{grown}", ids::editor_value("n", &marked)),
            ),
            // An agent removes the dot: the drawing changes, and the frame
            // stays where it was.
            Step::Cli(&["glyph", "remove-mark", "n", "dot"]),
            Step::ExpectValue(
                ids::EDITOR_VIEW,
                format!("{}{grown}", ids::editor_value("n", &plain)),
            ),
            // Zoom to Fit frames the drawing again: everything fits the band.
            Step::Press(ids::EDITOR_ZOOM_FIT),
            Step::ExpectValue(ids::EDITOR_VIEW, ids::editor_value("n", &plain)),
        ],
        env: Vec::new(),
    };
    run(&scenario).unwrap_or_else(|e| panic!("{e:#}"));
}
