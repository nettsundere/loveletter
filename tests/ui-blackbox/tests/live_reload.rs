//! Blackbox UI test: while a human watches the font in the app, an agent
//! edits it through the CLI. The app notices, says who changed what, and
//! redraws every glyph exactly as the CLI now reports it.
#![cfg(feature = "ui")]
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::Path;

use loveletter_ui_blackbox::{Scenario, Step, run};
use loveletter_ui_ids as ids;

/// A broad nib held at an angle, so every glyph's outline changes. A
/// rectangular nib is the slowest pen to draw with, because the sweep builds
/// one body per stroke. The whole font redraws in about a second in a debug build.
const BROAD_PEN: &str = r#"{"shape":"rect","width":110,"contrast":0.6,"angle_deg":30}"#;

fn cli_ok(font: Option<&Path>, args: &[&str]) -> serde_json::Value {
    loveletter_ui_blackbox::cli_ok(font, args).unwrap_or_else(|e| panic!("{e:#}"))
}

fn leak(s: String) -> &'static str {
    Box::leak(s.into_boxed_str())
}

/// A font made with `font new <dir> --family Demo` (latin-basic is the
/// default template), then `then`.
fn new_font(dir: &Path, then: &[&[&str]]) -> std::path::PathBuf {
    loveletter_ui_blackbox::made_font(dir, "Demo", "latin-basic", then)
        .unwrap_or_else(|e| panic!("{e:#}"))
}

fn outline_sha(ds: &Path, name: &str) -> String {
    let mut shown = cli_ok(Some(ds), &["glyph", "show", name])["glyph"].clone();
    shown.as_object_mut().unwrap().remove("effective_pen");
    let glyph: loveletter_font::Glyph = serde_json::from_value(shown).unwrap();
    loveletter_render::outline_sha(&glyph)
}

#[test]
fn edits_from_the_cli_show_up_live_with_who_did_what() {
    let dir = tempfile::tempdir().unwrap();
    let ds = new_font(dir.path(), &[]);
    let fresh = loveletter_ui_blackbox::glyph_counts(&ds).unwrap();
    // The test makes the same edits in a twin font first, so it knows what
    // to expect.
    let twin_dir = tempfile::tempdir().unwrap();
    let twin = new_font(twin_dir.path(), &[&["glyph", "derive", "--all"]]);
    let derived = loveletter_ui_blackbox::glyph_counts(&twin).unwrap();
    cli_ok(Some(&twin), &["font", "set-style", "--pen", BROAD_PEN]);
    let restyled_a = outline_sha(&twin, "A");
    assert_ne!(restyled_a, outline_sha(&ds, "A"));
    loveletter_ui_blackbox::cli_undo_latest(&twin).unwrap();
    cli_ok(
        Some(&twin),
        &["font", "set-metrics", "--italic-angle", "-12"],
    );
    let leaned_a = outline_sha(&twin, "A");
    assert_ne!(leaned_a, restyled_a);

    let scenario = Scenario {
        name: "live_reload",
        font: Some(ds.clone()),
        steps: vec![
            Step::ExpectValue(
                ids::STATUS_LABEL,
                ids::status_line(fresh.total, fresh.placeholder, 0, 0),
            ),
            Step::ExpectValue(ids::LAST_CHANGE_LABEL, String::new()),
            Step::Cli(&["glyph", "derive", "--all"]),
            Step::ExpectValue(
                ids::STATUS_LABEL,
                ids::status_line(derived.total, derived.placeholder, derived.derived, 0),
            ),
            Step::ExpectValue(
                ids::LAST_CHANGE_LABEL,
                ids::last_change_line("cli", &format!("derive {} glyphs", derived.derived)),
            ),
            Step::ExpectValue(leak(ids::glyph_cell("A")), "A derived".into()),
            Step::Cli(&["font", "set-style", "--pen", BROAD_PEN]),
            Step::ExpectValue(
                ids::LAST_CHANGE_LABEL,
                ids::last_change_line("cli", "set font style"),
            ),
            Step::ExpectValue(
                leak(ids::glyph_cell_view("A")),
                ids::outline_value(&restyled_a),
            ),
            Step::CliUndoLatest,
            Step::ExpectValue(
                ids::LAST_CHANGE_LABEL,
                ids::last_change_line("cli", "undo set font style"),
            ),
            // The slant is a font metric: when it changes, every stroked glyph
            // leans at once.
            Step::Cli(&["font", "set-metrics", "--italic-angle", "-12"]),
            Step::ExpectValue(
                ids::LAST_CHANGE_LABEL,
                ids::last_change_line("cli", "set metrics"),
            ),
            Step::ExpectValue(
                leak(ids::glyph_cell_view("A")),
                ids::outline_value(&leaned_a),
            ),
        ],
        env: Vec::new(),
    };
    run(&scenario).unwrap_or_else(|e| panic!("{e:#}"));

    let history = cli_ok(Some(&ds), &["history", "--limit", "3"]);
    // A new edit after an undo discards the undone entry, so the slant is
    // the newest entry and the derive is next.
    assert_eq!(history["entries"][0]["summary"], "set metrics");
    assert_eq!(history["entries"][0]["applied"], true);
    assert_eq!(
        history["entries"][1]["summary"],
        format!("derive {} glyphs", derived.derived)
    );
    assert_eq!(history["entries"][1]["applied"], true);
    assert_eq!(
        cli_ok(Some(&ds), &["font", "info"])["counts"]["derived"],
        derived.derived
    );
}
