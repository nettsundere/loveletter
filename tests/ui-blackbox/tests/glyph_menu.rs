//! Blackbox UI test: the Glyph menu adds, derives and deletes a glyph, each
//! exactly as `glyph new`, `glyph derive` and `glyph delete` do, and the CLI
//! sees the same state afterwards.
#![cfg(feature = "ui")]
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::Path;

use loveletter_ui_blackbox::{Platform, Scenario, Step, run};
use loveletter_ui_ids as ids;

fn cli_ok(font: Option<&Path>, args: &[&str]) -> serde_json::Value {
    loveletter_ui_blackbox::cli_ok(font, args).unwrap_or_else(|e| panic!("{e:#}"))
}

#[test]
fn the_glyph_menu_adds_derives_and_deletes_glyphs() {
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
    let n = loveletter_ui_blackbox::glyph_counts(&ds).unwrap().total;

    let scenario = Scenario {
        name: "glyph_menu",
        font: Some(ds.clone()),
        steps: vec![
            Step::OnlyOn(Platform::Linux, Box::new(Step::Press(ids::MENU_PRIMARY))),
            Step::Press(ids::MENU_GLYPH_NEW),
            Step::ExpectPresent(ids::NEW_GLYPH_SHEET),
            Step::Set(ids::NEW_GLYPH_NAME, "zed".into()),
            Step::Set(ids::NEW_GLYPH_UNICODE, "U+007A".into()),
            Step::Set(ids::NEW_GLYPH_ADVANCE, "600".into()),
            Step::Press(ids::NEW_GLYPH_CREATE),
            Step::ExpectValue(ids::STATUS_LABEL, ids::status_line(n + 1, n + 1, 0, 0)),
            // Derive the placeholder "a" by name.
            Step::Set(ids::EDITOR_GLYPH_FIELD, "a".into()),
            Step::OnlyOn(Platform::Linux, Box::new(Step::Press(ids::MENU_PRIMARY))),
            Step::Press(ids::MENU_GLYPH_DERIVE),
            Step::ExpectValue(ids::STATUS_LABEL, ids::status_line(n + 1, n, 1, 0)),
            // Delete "zed" by name.
            Step::Set(ids::EDITOR_GLYPH_FIELD, "zed".into()),
            Step::OnlyOn(Platform::Linux, Box::new(Step::Press(ids::MENU_PRIMARY))),
            Step::Press(ids::MENU_GLYPH_DELETE),
            Step::ExpectValue(ids::STATUS_LABEL, ids::status_line(n, n - 1, 1, 0)),
        ],
        env: Vec::new(),
    };
    run(&scenario).unwrap_or_else(|e| panic!("{e:#}"));

    // The CLI sees exactly what the menu did: zed is gone, and a is derived.
    let shown = cli_ok(Some(&ds), &["glyph", "show", "a"])["glyph"].clone();
    assert_eq!(shown["status"], "derived");
    assert_eq!(cli_ok(Some(&ds), &["font", "info"])["counts"]["total"], n);
    let list = cli_ok(Some(&ds), &["glyph", "list"])["glyphs"].clone();
    let names: Vec<&str> = list
        .as_array()
        .unwrap()
        .iter()
        .map(|g| g["name"].as_str().unwrap())
        .collect();
    assert!(!names.contains(&"zed"), "zed should be deleted: {names:?}");
}

/// New Glyph with "Ligature of" is `glyph new --ligature-of`: the ligature is
/// drawn from its parts, as wide as they are, in one step.
#[test]
fn the_new_glyph_sheet_makes_a_ligature_as_the_cli_does() {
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
    let width = ["o", "k"]
        .iter()
        .map(|g| {
            cli_ok(Some(&ds), &["glyph", "show", g])["glyph"]["advance"]
                .as_f64()
                .unwrap()
        })
        .sum::<f64>();

    let scenario = Scenario {
        name: "new_ligature",
        font: Some(ds.clone()),
        steps: vec![
            Step::OnlyOn(Platform::Linux, Box::new(Step::Press(ids::MENU_PRIMARY))),
            Step::Press(ids::MENU_GLYPH_NEW),
            Step::ExpectPresent(ids::NEW_GLYPH_SHEET),
            Step::Set(ids::NEW_GLYPH_NAME, "o_k".into()),
            Step::Set(ids::NEW_GLYPH_LIGATURE_OF, "o, k".into()),
            Step::Press(ids::NEW_GLYPH_CREATE),
            Step::ExpectCli(
                &["glyph", "show", "o_k"],
                "/glyph/ligature_of",
                serde_json::json!(["o", "k"]),
            ),
        ],
        env: Vec::new(),
    };
    run(&scenario).unwrap_or_else(|e| panic!("{e:#}"));

    let lig = cli_ok(Some(&ds), &["glyph", "show", "o_k"])["glyph"].clone();
    assert!(
        (lig["advance"].as_f64().unwrap() - width).abs() < 1e-6,
        "{lig}"
    );
    let history = cli_ok(Some(&ds), &["history"]);
    assert_eq!(history["entries"][0]["summary"], "new ligature o_k of o k");
}
