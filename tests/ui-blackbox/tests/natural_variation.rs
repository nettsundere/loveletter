//! Blackbox UI test: Font > Natural Variation varies the letters as
//! `font variants on` does. It makes the same variants, and the shaper
//! rotates them, so "mm" shows two forms. Pressing the item again runs
//! `font variants off`, and undo brings the variants back.
#![cfg(feature = "ui")]
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::{Path, PathBuf};

use loveletter_ui_blackbox::{Platform, Scenario, Step, run};
use loveletter_ui_ids as ids;
use serde_json::{Value, json};

fn cli_ok(font: Option<&Path>, args: &[&str]) -> Value {
    loveletter_ui_blackbox::cli_ok(font, args).unwrap_or_else(|e| panic!("{e:#}"))
}

/// A font with every glyph drawn, so its letters have strokes to vary.
fn new_font(dir: &Path) -> PathBuf {
    loveletter_ui_blackbox::made_font(dir, "Demo", "latin-basic", &[&["glyph", "derive", "--all"]])
        .unwrap_or_else(|e| panic!("{e:#}"))
}

/// GNOME keeps the font's commands in the primary menu's popover.
fn open_menu_on_linux() -> Step {
    Step::OnlyOn(Platform::Linux, Box::new(Step::Press(ids::MENU_PRIMARY)))
}

#[test]
fn natural_variation_is_font_variants_on_and_off() {
    let dir = tempfile::tempdir().unwrap();
    let ds = new_font(dir.path());
    // The same font, varied by the CLI, shows what the menu must write.
    let twin_dir = tempfile::tempdir().unwrap();
    let twin = new_font(twin_dir.path());
    let varied = cli_ok(Some(&twin), &["font", "variants", "on"]);
    let letters = varied["letters"].as_array().unwrap().len();
    let setting = varied["natural_variation"].clone();
    let shaped = cli_ok(Some(&twin), &["shape", "mm"])["glyphs"].clone();

    let steps = vec![
        Step::ExpectCli(&["font", "info"], "/natural_variation", Value::Null),
        // Natural Variation: the CLI's variants, and the shaper rotates them.
        open_menu_on_linux(),
        Step::Press(ids::MENU_NATURAL_VARIATION),
        Step::ExpectValue(ids::LAST_CHANGE_LABEL, ids::varied_line(true, letters)),
        Step::ExpectCli(&["font", "info"], "/natural_variation", setting),
        Step::ExpectCli(&["shape", "mm"], "/glyphs", shaped),
        // Pressing it again leaves every letter with one form.
        open_menu_on_linux(),
        Step::Press(ids::MENU_NATURAL_VARIATION),
        Step::ExpectValue(ids::LAST_CHANGE_LABEL, ids::varied_line(false, letters)),
        Step::ExpectCli(&["font", "info"], "/natural_variation", Value::Null),
        // Undo reverses the stop, so the letters vary again.
        open_menu_on_linux(),
        Step::Press(ids::MENU_UNDO),
        Step::ExpectCli(&["font", "info"], "/natural_variation/count", json!(3)),
    ];
    let scenario = Scenario {
        name: "natural_variation",
        font: Some(ds.clone()),
        steps,
        env: Vec::new(),
    };
    run(&scenario).unwrap_or_else(|e| panic!("{e:#}"));

    // Each press was one change of its own in the history.
    let history = cli_ok(Some(&ds), &["history"]);
    let summaries: Vec<&str> = history["entries"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|e| e["summary"].as_str())
        .collect();
    assert!(summaries.contains(&"vary letters naturally"), "{history}");
    assert!(summaries.contains(&"stop varying letters"), "{history}");
}
