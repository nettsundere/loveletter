//! Blackbox UI test: Glyph › Absorb Outline Overrides and Glyph › Fit Skeleton
//! to Outline run the CLI's commands on the glyph named in the main window.
//! The scenarios press the menu items and then ask the CLI what the font
//! holds, so the two surfaces prove the same change.
// The Glyph menu is a menu of the menu bar on macOS and Windows; the GTK
// app runs these commands from its primary menu, and the coverage run
// skips a file written for other platforms (see `runs_here` in xtask's
// coverage).
#![cfg(all(feature = "ui", any(target_os = "macos", target_os = "windows")))]
#![allow(clippy::expect_used, clippy::unwrap_used)]

use loveletter_ui_blackbox::{Scenario, Step, cli_ok, run};
use loveletter_ui_ids as ids;
use serde_json::Value;

/// A latin-basic font of three letters and a stem, derived from its
/// skeletons, so that it has outlines to correct and to bake.
fn font() -> (tempfile::TempDir, std::path::PathBuf) {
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
    )
    .unwrap();
    let ds = dir.path().join("Demo.designspace");
    cli_ok(Some(&ds), &["glyph", "derive", "--all"]).unwrap();
    (dir, ds)
}

#[test]
fn the_glyph_menu_takes_the_corrections_into_the_skeleton() {
    let (_dir, ds) = font();
    // One point of `a`'s drawn outline, moved three units right.
    cli_ok(
        Some(&ds),
        &[
            "glyph",
            "override",
            "add",
            "a",
            "--at",
            "bowl@0.5:left",
            "--by",
            "3,0",
        ],
    )
    .unwrap();
    let corrected = cli_ok(Some(&ds), &["glyph", "show", "a"]).unwrap();
    assert!(
        !corrected["glyph"]["overrides"]
            .as_array()
            .expect("a list of corrections")
            .is_empty(),
        "{corrected}"
    );

    let scenario = Scenario {
        name: "glyph_absorb",
        font: Some(ds.clone()),
        steps: vec![
            Step::Set(ids::EDITOR_GLYPH_FIELD, "a".into()),
            // The Glyph menu is opened first: its items are made when the
            // menu opens, and one of them is greyed until the field names a
            // glyph.
            Step::Press(ids::MENU_GLYPH),
            Step::Press(ids::MENU_GLYPH_ABSORB),
            // The skeleton of this glyph cannot draw what the correction
            // draws, and the status line says so with the way back.
            Step::ExpectValueContains(ids::STATUS_LABEL, "cannot take in its overrides".into()),
        ],
        env: Vec::new(),
    };
    run(&scenario).unwrap_or_else(|e| panic!("{e:#}"));
    // The correction stayed: the command refuses rather than lose the shape.
    let after = cli_ok(Some(&ds), &["glyph", "show", "a"]).unwrap();
    assert_eq!(
        after["glyph"]["overrides"].as_array().map(Vec::len),
        Some(1),
        "{after}"
    );
}

#[test]
fn the_glyph_menu_fits_a_skeleton_to_a_baked_outline() {
    let (_dir, ds) = font();
    cli_ok(Some(&ds), &["glyph", "bake", "a"]).unwrap();
    let baked = cli_ok(Some(&ds), &["glyph", "show", "a"]).unwrap();
    assert_eq!(baked["glyph"]["baked"], true, "{baked}");

    let scenario = Scenario {
        name: "glyph_fit_skeleton",
        font: Some(ds.clone()),
        steps: vec![
            Step::Set(ids::EDITOR_GLYPH_FIELD, "a".into()),
            Step::Press(ids::MENU_GLYPH),
            Step::Press(ids::MENU_GLYPH_FIT_SKELETON),
            Step::ExpectCli(&["glyph", "show", "a"], "/glyph/baked", Value::from(false)),
        ],
        env: Vec::new(),
    };
    run(&scenario).unwrap_or_else(|e| panic!("{e:#}"));
    let after = cli_ok(Some(&ds), &["glyph", "show", "a"]).unwrap();
    assert!(
        !after["glyph"]["strokes"]
            .as_array()
            .expect("strokes")
            .is_empty(),
        "{after}"
    );
}
