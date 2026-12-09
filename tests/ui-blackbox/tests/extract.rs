//! Blackbox UI test: Extract Strokes in the editor recovers strokes from a
//! baked outline, as `glyph extract-strokes --keep-reference` does. The
//! status shows how closely the derived outline matches the original. The
//! original stays underneath as the foreground reference. The CLI reads
//! both: strokes that define the glyph again, and a reference file on disk.
//! The extraction is one undo step.
#![cfg(feature = "ui")]
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::Path;

use loveletter_ui_blackbox::{Scenario, Step, run};
use loveletter_ui_ids as ids;

fn cli_ok(font: Option<&Path>, args: &[&str]) -> serde_json::Value {
    loveletter_ui_blackbox::cli_ok(font, args).unwrap_or_else(|e| panic!("{e:#}"))
}

#[test]
fn extract_strokes_keeps_the_original_and_shows_the_fidelity() {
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
        name: "extract",
        font: Some(ds.clone()),
        steps: vec![
            Step::Set(ids::EDITOR_GLYPH_FIELD, "o".into()),
            Step::Press(ids::EDITOR_OPEN),
            Step::ExpectPresent(ids::EDITOR_WINDOW),
            // There is nothing to extract from yet, because strokes define
            // `o`. So the button is disabled, instead of waiting to refuse.
            Step::ExpectEnabled(ids::EDITOR_EXTRACT_STROKES, false),
            // Bake: the outline is now the source, an example to learn from.
            Step::Press(ids::EDITOR_BAKE),
            Step::Cli(&["glyph", "show", "o"]),
            Step::ExpectEnabled(ids::EDITOR_EXTRACT_STROKES, true),
            // Extract: strokes define the glyph again. The status shows how
            // closely, and the canvas draws the original as the reference.
            Step::Press(ids::EDITOR_EXTRACT_STROKES),
            Step::ExpectValueContains(ids::EDITOR_STATUS, "fidelity".into()),
            Step::ExpectValueContains(ids::EDITOR_VIEW, ":fg".into()),
        ],
        env: Vec::new(),
    };
    run(&scenario).unwrap_or_else(|e| panic!("{e:#}"));

    // The CLI reads what the button did: strokes, no longer baked, and the
    // original outline kept as the foreground reference, in a file that
    // exists.
    let shown = cli_ok(Some(&ds), &["glyph", "show", "o"])["glyph"].clone();
    assert_eq!(shown["baked"], false, "{shown}");
    assert!(
        !shown["strokes"].as_array().unwrap().is_empty(),
        "strokes were extracted: {shown}"
    );
    let reference = shown["foreground"]
        .as_str()
        .expect("a foreground reference");
    let svg = std::fs::read_to_string(reference).expect("the reference file exists");
    assert!(svg.contains("<path d=\""), "{svg}");
    // One undo step takes the whole extraction back: baked again, no reference.
    let undone = loveletter_ui_blackbox::cli_undo_latest(&ds).unwrap();
    assert_eq!(undone["undone"][0]["summary"], "extract strokes o");
    let restored = cli_ok(Some(&ds), &["glyph", "show", "o"])["glyph"].clone();
    assert_eq!(restored["baked"], true, "{restored}");
    assert!(restored["foreground"].is_null(), "{restored}");
}
