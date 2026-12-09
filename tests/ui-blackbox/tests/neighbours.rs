//! Blackbox UI test: the editor sets the glyph between context letters, as
//! `glyph context` lays them out. In a joined font, the editor also draws
//! where the letter plugs into them, as `glyph plugs` reports.
//!
//! - Show Neighbours turns the context letters on and off. They are on by
//!   default in a joined font.
//! - The context field takes a context that the person types. The app
//!   remembers it for the font, so the CLI uses it too.
//! - Shift with the primary modifier and an arrow puts the selected end on a
//!   plug, as `glyph plug` does.
#![cfg(feature = "ui")]
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::{Path, PathBuf};

use loveletter_ui_blackbox::{Scenario, Step, run};
use loveletter_ui_ids as ids;
use serde_json::{Value, json};

fn cli_ok(font: Option<&Path>, args: &[&str]) -> Value {
    loveletter_ui_blackbox::cli_ok(font, args).unwrap_or_else(|e| panic!("{e:#}"))
}

fn leak(s: String) -> &'static str {
    Box::leak(s.into_boxed_str())
}

/// A drawn latin font with a family of its own. The app keeps the remembered
/// context by family, and every scenario here shares one settings file.
fn drawn_font(dir: &Path, family: &str, then: &[&[&str]]) -> PathBuf {
    let mut commands: Vec<&[&str]> = vec![&["glyph", "derive", "--all"]];
    commands.extend_from_slice(then);
    loveletter_ui_blackbox::made_font(dir, family, "latin-basic", &commands)
        .unwrap_or_else(|e| panic!("{e:#}"))
}

/// The glyph's outline hash, as the canvas value carries it.
fn sha_of(ds: &Path, name: &str) -> String {
    let mut shown = cli_ok(Some(ds), &["glyph", "show", name])["glyph"].clone();
    shown.as_object_mut().unwrap().remove("effective_pen");
    let glyph: loveletter_font::Glyph = serde_json::from_value(shown).unwrap();
    loveletter_render::outline_sha(&glyph)
}

/// The text that `context` adds to the canvas value, built from the CLI's
/// own numbers.
fn neighbours_tail(ds: &Path, glyph: &str, context: &str) -> String {
    let around = cli_ok(Some(ds), &["glyph", "context", glyph, "--with", context]);
    ids::editor_neighbours_suffix(
        context,
        around["before"].as_f64().unwrap(),
        around["after"].as_f64().unwrap(),
        around["joined"].as_bool().unwrap(),
    )
}

#[test]
fn neighbours_show_the_cli_context_and_remember_a_typed_one() {
    let dir = tempfile::tempdir().unwrap();
    let ds = drawn_font(dir.path(), "Neighbourly", &[]);
    let sha = sha_of(&ds, "n");
    let plain = ids::editor_value("n", &sha);
    let default = format!("{plain}{}", neighbours_tail(&ds, "n", "n_n"));
    let typed = format!("{plain}{}", neighbours_tail(&ds, "n", "o_e"));

    let scenario = Scenario {
        name: "neighbours",
        font: Some(ds.clone()),
        steps: vec![
            Step::Set(ids::EDITOR_GLYPH_FIELD, "n".into()),
            Step::Press(ids::EDITOR_OPEN),
            Step::ExpectPresent(ids::EDITOR_WINDOW),
            // Letters that do not join are drawn alone at first.
            Step::ExpectValue(ids::EDITOR_VIEW, plain.clone()),
            // Show Neighbours: n between n's, as `glyph context` sets it.
            Step::Press(ids::EDITOR_SHOW_NEIGHBOURS),
            Step::ExpectValue(ids::EDITOR_VIEW, default),
            // A context that the person types. The editor shows it at once
            // and remembers it for the font, so the CLI sets the glyph the
            // same way.
            Step::Set(ids::EDITOR_NEIGHBOURS, "o_e".into()),
            Step::ExpectValue(ids::EDITOR_VIEW, typed),
            Step::ExpectCli(&["glyph", "context", "n"], "/context", json!("o_e")),
            // The shortcut hides them again.
            Step::Key("primary+shift+n"),
            Step::ExpectValue(ids::EDITOR_VIEW, plain),
        ],
        env: Vec::new(),
    };
    run(&scenario).unwrap_or_else(|e| panic!("{e:#}"));
}

#[test]
fn a_joined_letter_shows_its_joins_and_plugs_an_end_in_from_the_keyboard() {
    let dir = tempfile::tempdir().unwrap();
    let ds = drawn_font(dir.path(), "Joined", &[&["font", "join", "on", "--force"]]);
    let sha = sha_of(&ds, "n");
    let plugs = cli_ok(Some(&ds), &["glyph", "plugs", "n"]);
    let ends = plugs["ends"].as_array().unwrap();
    let plugged: Vec<String> = ends
        .iter()
        .filter_map(|e| e["plugged"].as_str().map(str::to_owned))
        .collect();
    let exit_at = ends.iter().position(|e| e["side"] == "exit").unwrap();
    let exit_handle = ends[exit_at]["handle"].as_str().unwrap().to_owned();
    // In a joined font the neighbours are on by default. The editor shows the
    // joins on either side and names the plugs that the letter's ends sit on.
    let opened = format!(
        "{}{}{}",
        ids::editor_value("n", &sha),
        neighbours_tail(&ds, "n", "n_n"),
        ids::editor_plugged_suffix(&plugged)
    );
    assert!(opened.contains(":joined"), "{opened}");

    let scenario = Scenario {
        name: "neighbours_joined",
        font: Some(ds.clone()),
        steps: vec![
            Step::Set(ids::EDITOR_GLYPH_FIELD, "n".into()),
            Step::Press(ids::EDITOR_OPEN),
            Step::ExpectPresent(ids::EDITOR_WINDOW),
            Step::ExpectValue(ids::EDITOR_VIEW, opened),
            // Move the end where the pen stops onto the low exit plug.
            Step::Press(leak(exit_handle)),
            Step::Key("primary+shift+down"),
            Step::ExpectValueContains(ids::EDITOR_STATUS, "exit-low".into()),
            Step::ExpectCli(
                leak_args(&["glyph", "plugs", "n"]),
                leak(format!("/ends/{exit_at}/plugged")),
                json!("exit-low"),
            ),
            Step::ExpectValueContains(ids::EDITOR_VIEW, "exit-low".into()),
        ],
        env: Vec::new(),
    };
    run(&scenario).unwrap_or_else(|e| panic!("{e:#}"));
}

fn leak_args(args: &[&str]) -> &'static [&'static str] {
    let owned: Vec<&'static str> = args.iter().map(|a| leak((*a).to_owned())).collect();
    Box::leak(owned.into_boxed_slice())
}
