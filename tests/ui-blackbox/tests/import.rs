//! Blackbox UI test: a letter brought in from a picture is a glyph that the
//! app shows. The test renders the sheet first, and the CLI traces it into a
//! fresh font. The editor's canvas then reports exactly the drawing that the
//! CLI wrote. That is what "the GUI shows the same state" means for an import.
//!
//! The recognition half of `font import-glyphs` is not here because the GUI
//! cannot observe a recogniser. The CLI layer tests it, where the reader's
//! reply is visible. This scenario tests the import itself on both platforms.
//! It takes the path without a reader, which shares every step with it.
#![cfg(feature = "ui")]
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::Path;

use loveletter_ui_blackbox::{Scenario, Step, run};
use loveletter_ui_ids as ids;

fn cli_ok(font: Option<&Path>, args: &[&str]) -> serde_json::Value {
    loveletter_ui_blackbox::cli_ok(font, args).unwrap_or_else(|e| panic!("{e:#}"))
}

#[test]
fn the_editor_shows_a_letter_imported_from_a_picture() {
    let sheet_dir = tempfile::tempdir().unwrap();
    cli_ok(
        None,
        &[
            "font",
            "new",
            sheet_dir.path().to_str().unwrap(),
            "--family",
            "Sheet",
            "--template",
            "latin-basic",
        ],
    );
    let sheet_font = sheet_dir.path().join("Sheet.designspace");
    let sheet = sheet_dir.path().join("sheet.png");
    cli_ok(
        Some(&sheet_font),
        &[
            "render",
            "text",
            "o",
            "--out",
            sheet.to_str().unwrap(),
            "--height",
            "256",
        ],
    );

    // A fresh font, so the only glyph with a drawing is the imported one.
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
    let imported = cli_ok(
        Some(&ds),
        &[
            "font",
            "scan",
            "--file",
            sheet.to_str().unwrap(),
            "--letters",
            "o",
        ],
    );
    assert_eq!(imported["imported"][0]["ch"], "o", "{imported}");

    let mut shown = cli_ok(Some(&ds), &["glyph", "show", "o"])["glyph"].clone();
    shown.as_object_mut().unwrap().remove("effective_pen");
    let glyph: loveletter_font::Glyph = serde_json::from_value(shown).unwrap();
    let sha = loveletter_render::outline_sha(&glyph);

    let scenario = Scenario {
        name: "import",
        font: Some(ds),
        steps: vec![
            Step::Set(ids::EDITOR_GLYPH_FIELD, "o".into()),
            Step::Press(ids::EDITOR_OPEN),
            Step::ExpectPresent(ids::EDITOR_WINDOW),
            // The canvas shows the glyph the sheet was traced into.
            Step::ExpectValue(ids::EDITOR_VIEW, ids::editor_value("o", &sha)),
        ],
        env: Vec::new(),
    };
    run(&scenario).unwrap_or_else(|e| panic!("{e:#}"));
}
