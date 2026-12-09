//! Blackbox UI test for automatic kerning:
//! - Font > Auto Kern kerns the font as `kern auto` does. From then on, the
//!   kerning follows the shapes.
//! - The Spacing & Kerning window shows the state of the kerning, as
//!   `kern list` does.
//! - Font > Stop Auto Kern is `kern auto --off`. After it, an edit leaves the
//!   table as it was.
//! - Undoing the stop makes the kerning follow the shapes again.
//!
//! For a font whose table an older measure made, the app reports that the
//! table waits, and why, until Auto Kern runs.
#![cfg(feature = "ui")]
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::{Path, PathBuf};

use loveletter_ui_blackbox::{Platform, Scenario, Step, run};
use loveletter_ui_ids as ids;
use serde_json::{Value, json};

fn cli_ok(font: Option<&Path>, args: &[&str]) -> Value {
    loveletter_ui_blackbox::cli_ok(font, args).unwrap_or_else(|e| panic!("{e:#}"))
}

/// A font with every glyph drawn, so there is something to kern.
fn new_font(dir: &Path) -> PathBuf {
    drawn_font(dir, &[])
}

/// The same font kerned by `kern auto`.
fn kerned_font(dir: &Path) -> PathBuf {
    drawn_font(dir, &[&["kern", "auto"]])
}

fn drawn_font(dir: &Path, then: &[&[&str]]) -> PathBuf {
    let mut commands: Vec<&[&str]> = vec![&["glyph", "derive", "--all"]];
    commands.extend_from_slice(then);
    loveletter_ui_blackbox::made_font(dir, "Demo", "latin-basic", &commands)
        .unwrap_or_else(|e| panic!("{e:#}"))
}

/// GNOME keeps the font's commands in the primary menu's popover.
fn open_menu_on_linux() -> Step {
    Step::OnlyOn(Platform::Linux, Box::new(Step::Press(ids::MENU_PRIMARY)))
}

fn open(item: &'static str) -> [Step; 2] {
    [open_menu_on_linux(), Step::Press(item)]
}

#[test]
fn auto_kern_makes_kerning_follow_until_it_is_stopped() {
    let dir = tempfile::tempdir().unwrap();
    let ds = new_font(dir.path());
    // The same font, kerned by the CLI. The menu must write the same table.
    let twin_dir = tempfile::tempdir().unwrap();
    let twin = kerned_font(twin_dir.path());
    let table = cli_ok(Some(&twin), &["kern", "list"])["pairs"].clone();
    assert!(!table.as_array().unwrap().is_empty(), "nothing was kerned");
    let side = cli_ok(Some(&ds), &["glyph", "measure", "o"])["left_sidebearing"].clone();

    let mut steps = Vec::new();
    // There is nothing to stop yet.
    steps.push(Step::ExpectCli(
        &["kern", "list"],
        "/state",
        json!("stopped"),
    ));
    steps.extend(open(ids::MENU_SPACING));
    steps.push(Step::ExpectValue(
        ids::SPACING_KERNING_STATE,
        "No automatic kerning yet".into(),
    ));
    steps.push(Step::Press(ids::SPACING_CLOSE));
    steps.push(open_menu_on_linux());
    steps.push(Step::ExpectEnabled(ids::MENU_STOP_AUTO_KERN, false));
    // Auto Kern writes the CLI's table, and the kerning follows the shapes.
    steps.push(Step::Press(ids::MENU_AUTO_KERN));
    steps.push(Step::AwaitWork(ids::AUTO_KERN_PROGRESS));
    steps.push(Step::ExpectValueContains(
        ids::LAST_CHANGE_LABEL,
        "Kerned".into(),
    ));
    steps.push(Step::ExpectCli(&["kern", "list"], "/pairs", table.clone()));
    steps.push(Step::ExpectCli(
        &["kern", "list"],
        "/state",
        json!("follows"),
    ));
    steps.extend(open(ids::MENU_SPACING));
    steps.push(Step::ExpectValue(
        ids::SPACING_KERNING_STATE,
        "Kerning follows the shapes".into(),
    ));
    steps.push(Step::Press(ids::SPACING_CLOSE));
    // Stop Auto Kern: `kern auto --off`.
    steps.push(open_menu_on_linux());
    steps.push(Step::ExpectEnabled(ids::MENU_STOP_AUTO_KERN, true));
    steps.push(Step::Press(ids::MENU_STOP_AUTO_KERN));
    steps.push(Step::ExpectValue(
        ids::LAST_CHANGE_LABEL,
        ids::auto_kern_stopped_line(),
    ));
    steps.push(Step::ExpectCli(
        &["kern", "list"],
        "/state",
        json!("stopped"),
    ));
    // An edit now leaves the table as it was.
    steps.extend(open(ids::MENU_SPACING));
    steps.push(Step::ExpectValue(
        ids::SPACING_KERNING_STATE,
        "Kerning stays as it is".into(),
    ));
    steps.push(Step::Set(ids::SPACING_GLYPH, "o".into()));
    steps.push(Step::Set(ids::SPACING_LEFT, "90".into()));
    steps.push(Step::Press(ids::SPACING_SET_SIDEBEARINGS));
    steps.push(Step::ExpectCli(
        &["glyph", "measure", "o"],
        "/left_sidebearing",
        json!(90.0),
    ));
    steps.push(Step::ExpectCli(&["kern", "list"], "/pairs", table.clone()));
    // Undo the edit, then the stop: the kerning follows again.
    steps.push(open_menu_on_linux());
    steps.push(Step::Press(ids::MENU_UNDO));
    steps.push(Step::ExpectCli(
        &["glyph", "measure", "o"],
        "/left_sidebearing",
        side,
    ));
    steps.push(open_menu_on_linux());
    steps.push(Step::Press(ids::MENU_UNDO));
    steps.push(Step::ExpectCli(
        &["kern", "list"],
        "/state",
        json!("follows"),
    ));
    steps.extend(open(ids::MENU_SPACING));
    steps.push(Step::ExpectValue(
        ids::SPACING_KERNING_STATE,
        "Kerning follows the shapes".into(),
    ));
    steps.push(Step::Press(ids::SPACING_CLOSE));
    let scenario = Scenario {
        name: "kern_follows",
        font: Some(ds.clone()),
        steps,
        env: Vec::new(),
    };
    run(&scenario).unwrap_or_else(|e| panic!("{e:#}"));

    // The stop made one change of its own: `kern auto --off` in the history.
    let history = cli_ok(Some(&ds), &["history"]);
    let summaries: Vec<&str> = history["entries"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|e| e["summary"].as_str())
        .collect();
    assert!(
        summaries.contains(&"kerning stops following the shapes"),
        "{summaries:?}"
    );
    assert_eq!(cli_ok(Some(&ds), &["kern", "list"])["pairs"], table);
}

/// A table that an older measure made stays as it is until Auto Kern runs.
/// The window reports this, and so does an edit. Auto Kern then uses the
/// current measure.
#[test]
fn a_font_kerned_by_an_older_measure_says_it_waits_until_auto_kern() {
    let dir = tempfile::tempdir().unwrap();
    let ds = kerned_font(dir.path());
    let listed = cli_ok(Some(&ds), &["kern", "list"]);
    let measure = listed["run"]["measure"].as_u64().unwrap();
    // The font as an older build left it: its table carries the stamp of
    // the measure before this one.
    let lib = dir.path().join("Demo-Regular.ufo").join("lib.plist");
    let text = std::fs::read_to_string(&lib).unwrap();
    let stamped = text.replacen(
        &format!("<key>measure</key>\n\t\t\t<integer>{measure}</integer>"),
        &format!(
            "<key>measure</key>\n\t\t\t<integer>{}</integer>",
            measure - 1
        ),
        1,
    );
    assert_ne!(
        stamped, text,
        "the run's shape in the lib changed; update this test"
    );
    std::fs::write(&lib, stamped).unwrap();
    let waiting = cli_ok(Some(&ds), &["kern", "list"]);
    assert_eq!(waiting["state"], "waits", "{waiting}");
    let table = waiting["pairs"].clone();

    let mut steps = Vec::new();
    steps.extend(open(ids::MENU_SPACING));
    steps.push(Step::ExpectValueContains(
        ids::SPACING_KERNING_STATE,
        "the table stays as it is. Auto Kern takes the current measure.".into(),
    ));
    // An edit that would have kerned its glyph again reports that the table
    // stayed as it was.
    steps.push(Step::Set(ids::SPACING_GLYPH, "o".into()));
    steps.push(Step::Set(ids::SPACING_LEFT, "90".into()));
    steps.push(Step::Press(ids::SPACING_SET_SIDEBEARINGS));
    steps.push(Step::ExpectLastChangeFromHistory);
    steps.push(Step::ExpectValueContains(
        ids::LAST_CHANGE_LABEL,
        ids::kerning_waited_line(),
    ));
    steps.push(Step::ExpectCli(&["kern", "list"], "/pairs", table));
    steps.push(Step::ExpectCli(&["kern", "list"], "/state", json!("waits")));
    // A run that waits can be stopped, as `kern auto --off` accepts it. Auto
    // Kern then uses the current measure, and after that the kerning follows.
    steps.push(open_menu_on_linux());
    steps.push(Step::ExpectEnabled(ids::MENU_STOP_AUTO_KERN, true));
    steps.push(Step::Press(ids::MENU_AUTO_KERN));
    steps.push(Step::AwaitWork(ids::AUTO_KERN_PROGRESS));
    steps.push(Step::ExpectCli(
        &["kern", "list"],
        "/state",
        json!("follows"),
    ));
    steps.extend(open(ids::MENU_SPACING));
    steps.push(Step::ExpectValue(
        ids::SPACING_KERNING_STATE,
        "Kerning follows the shapes".into(),
    ));
    steps.push(Step::Press(ids::SPACING_CLOSE));
    let scenario = Scenario {
        name: "kern_waits",
        font: Some(ds.clone()),
        steps,
        env: Vec::new(),
    };
    run(&scenario).unwrap_or_else(|e| panic!("{e:#}"));
    assert_eq!(
        cli_ok(Some(&ds), &["kern", "list"])["run"]["measure"],
        measure
    );
}
