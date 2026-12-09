//! Blackbox UI test: the Vertical box beside the preview sets the typed
//! text as a column, exactly as `render text --vertical` lays it out. When an
//! agent runs `font vertical on`, the preview updates live. The brackets turn
//! and the full stop moves to the upper right, in the window as in the CLI.
//! With the box off again, the line looks as it did, with or without forms.
#![cfg(feature = "ui")]
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::{Path, PathBuf};

use loveletter_ui_blackbox::{Scenario, Step, run};
use loveletter_ui_ids as ids;
use serde_json::Value;

fn cli_ok(font: Option<&Path>, args: &[&str]) -> Value {
    loveletter_ui_blackbox::cli_ok(font, args).unwrap_or_else(|e| panic!("{e:#}"))
}

/// A Japanese font: the template draws 「」ー。 with the rest of the kana.
fn kana_font(dir: &Path) -> PathBuf {
    cli_ok(
        None,
        &[
            "font",
            "new",
            dir.to_str().unwrap(),
            "--family",
            "Kana",
            "--template",
            "kana-basic",
        ],
    );
    dir.join("Kana.designspace")
}

const TEXT: &str = "「ー。」";

/// The name that `layout` gives to the line of `TEXT`.
fn line_sha(ds: &Path) -> String {
    cli_ok(Some(ds), &["layout", TEXT])["layout_sha"]
        .as_str()
        .unwrap()
        .to_owned()
}

/// The name that `render text --vertical` gives to the column of `TEXT`.
fn column_sha(ds: &Path, png: &Path) -> String {
    cli_ok(
        Some(ds),
        &[
            "render",
            "text",
            TEXT,
            "--vertical",
            "--out",
            png.to_str().unwrap(),
        ],
    )["layout_sha"]
        .as_str()
        .unwrap()
        .to_owned()
}

/// The names of the vertical forms that the font holds.
fn vert_forms(ds: &Path) -> Vec<String> {
    let mut names: Vec<String> = cli_ok(Some(ds), &["glyph", "list"])["glyphs"]
        .as_array()
        .unwrap()
        .iter()
        .map(|g| g["name"].as_str().unwrap().to_owned())
        .filter(|n| n.ends_with(".vert"))
        .collect();
    names.sort();
    names
}

#[test]
fn vertical_box_sets_the_preview_as_a_column_as_the_cli_does() {
    let dir = tempfile::tempdir().unwrap();
    let ds = kana_font(dir.path());
    let line = line_sha(&ds);
    let column = column_sha(&ds, &dir.path().join("column.png"));
    // Without forms, the column is the layout of the line drawn down the
    // page. It has the same glyphs at the same places, so it gets the same
    // name. The preview marks a column with its own prefix (`column:`), so
    // the effect of the box still shows.
    assert_eq!(line, column);

    // The test takes the agent's step on the twin first, so it knows the
    // column with the forms before the window shows it.
    let twin_dir = tempfile::tempdir().unwrap();
    let twin = kana_font(twin_dir.path());
    let on = cli_ok(Some(&twin), &["font", "vertical", "on"]);
    let made: Vec<&str> = on["made"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m.as_str().unwrap())
        .collect();
    assert!(
        made.contains(&"uni300C.vert") && made.contains(&"uni3002.vert"),
        "{on}"
    );
    let with_forms = column_sha(&twin, &twin_dir.path().join("column.png"));
    assert_ne!(column, with_forms);
    // The forms appear only in a column: the line looks as before.
    assert_eq!(line_sha(&twin), line);

    let scenario = Scenario {
        name: "vertical",
        font: Some(ds.clone()),
        steps: vec![
            Step::Set(ids::PREVIEW_TEXT, TEXT.into()),
            Step::ExpectValue(ids::PREVIEW_VIEW, ids::preview_value(&line)),
            Step::Press(ids::PREVIEW_VERTICAL),
            Step::ExpectValue(ids::PREVIEW_VIEW, ids::preview_column_value(&column)),
            // An agent runs `font vertical on` while the person watches. The
            // column picks up the forms as they arrive.
            Step::Cli(&["font", "vertical", "on"]),
            Step::ExpectValue(ids::PREVIEW_VIEW, ids::preview_column_value(&with_forms)),
            Step::ExpectValue(
                ids::LAST_CHANGE_LABEL,
                ids::last_change_line("cli", "vertical text on"),
            ),
            Step::ExpectCli(
                &["glyph", "show", "uni300C.vert"],
                "/glyph/alternate/feature",
                Value::from("vert"),
            ),
            Step::Press(ids::PREVIEW_VERTICAL),
            Step::ExpectValue(ids::PREVIEW_VIEW, ids::preview_value(&line)),
        ],
        env: Vec::new(),
    };
    run(&scenario).unwrap_or_else(|e| panic!("{e:#}"));

    // The font that the window showed matches the twin, form for form.
    assert_eq!(vert_forms(&ds), vert_forms(&twin));
    assert_eq!(cli_ok(Some(&ds), &["font", "info"])["vertical"], true);
}
