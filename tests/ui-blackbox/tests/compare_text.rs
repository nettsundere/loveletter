//! Blackbox UI test: Font › Compare Text… sets the same text in labelled
//! rows, one per source, as `loveletter render rows` sets them. The window
//! opens with a row for every style of the family. A person types the text,
//! adds the font as it stood one change ago, an installed font, and a copy
//! of the font twice: once under the caption that names its folder, once
//! under a caption of their own. Then they remove a style. An agent then changes a glyph from the CLI, and the open
//! window sets the rows again on its own. At every step the picture names
//! what each row drew, and that is what the CLI's `render rows` replies for
//! a twin font that took the same changes. The installed font comes from the
//! folder that the scenario names (`LOVELETTER_INSTALLED_FONTS`), never from
//! this machine's own.
#![cfg(feature = "ui")]
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::Path;

use loveletter_ui_blackbox::{Platform, Scenario, Step, run};
use loveletter_ui_ids as ids;

const INSTALLED: &str = "LOVELETTER_INSTALLED_FONTS";
const TEXT: &str = "Hamburgefonstiv";

/// The CLI's `result` for `args` on `font`, with the installed fonts read
/// from `installed`.
fn cli(font: &Path, installed: &Path, args: &[&str]) -> serde_json::Value {
    let out = std::process::Command::new(loveletter_ui_blackbox::cli_binary().unwrap())
        .env(INSTALLED, installed)
        .arg("--font")
        .arg(font)
        .args(args)
        .output()
        .unwrap();
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert!(out.status.success() && v["ok"] == true, "{args:?}: {v}");
    v["result"].clone()
}

fn leak(s: String) -> &'static str {
    Box::leak(s.into_boxed_str())
}

/// What the picture says for these rows of the twin, as `render rows`
/// replies them, and the status line for them.
fn expected(twin: &Path, installed: &Path, picture: &Path, rows: &[&str]) -> (String, String) {
    let mut args = vec!["render", "rows", TEXT, "--out", picture.to_str().unwrap()];
    for row in rows {
        args.push("--row");
        args.push(row);
    }
    let reply = cli(twin, installed, &args);
    let set = reply["rows"].as_array().unwrap();
    let shown: Vec<(&str, &str, &str)> = set
        .iter()
        .map(|r| {
            (
                r["source"].as_str().unwrap(),
                r["label"].as_str().unwrap(),
                r["layout_sha"].as_str().unwrap(),
            )
        })
        .collect();
    let sources: Vec<&str> = shown.iter().map(|(s, _, _)| *s).collect();
    assert_eq!(sources, rows, "{reply}");
    let lacking: Vec<(&str, &str)> = set
        .iter()
        .filter(|r| !r["missing"].as_str().unwrap().is_empty())
        .map(|r| {
            (
                r["source"].as_str().unwrap(),
                r["missing"].as_str().unwrap(),
            )
        })
        .collect();
    (
        ids::compare_text_picture_value(&shown),
        ids::compare_text_status(set.len(), &lacking),
    )
}

#[test]
fn compare_text_sets_the_rows_that_render_rows_sets() {
    let dir = tempfile::tempdir().unwrap();
    let installed = dir.path().join("installed");
    std::fs::create_dir_all(&installed).unwrap();
    // The installed font: the same template under another family.
    let alpha =
        loveletter_ui_blackbox::made_font(&dir.path().join("alpha"), "Alpha", "latin-basic", &[])
            .unwrap_or_else(|e| panic!("{e:#}"));
    let ttf = installed.join("Alpha-Regular.ttf");
    cli(
        &alpha,
        &installed,
        &["font", "build", "--out", ttf.to_str().unwrap()],
    );
    // The app's font and its twin: a family of two styles, drawn, and one
    // change, so that the font one change ago differs from the font now.
    let recipe: &[&[&str]] = &[
        &["glyph", "derive", "--all"],
        &["font", "add-style", "Bold"],
    ];
    let ds =
        loveletter_ui_blackbox::made_font(&dir.path().join("app"), "Demo", "latin-basic", recipe)
            .unwrap_or_else(|e| panic!("{e:#}"));
    let twin =
        loveletter_ui_blackbox::made_font(&dir.path().join("twin"), "Demo", "latin-basic", recipe)
            .unwrap_or_else(|e| panic!("{e:#}"));
    // A copy of the font in a folder of its own, as a person keeps the font
    // from before a change.
    let copy = loveletter_ui_blackbox::made_font(
        &dir.path().join("before"),
        "Demo",
        "latin-basic",
        recipe,
    )
    .unwrap_or_else(|e| panic!("{e:#}"));
    let copy_path = leak(copy.display().to_string());
    let copy_row = leak(format!("font:{copy_path}"));
    let copy_named = leak(ids::compare_text_row_source(copy_row, "old"));
    let left = cli(&twin, &installed, &["glyph", "measure", "o"])["left_sidebearing"]
        .as_f64()
        .unwrap();
    let first = leak((left + 40.0).to_string());
    let second = leak((left + 90.0).to_string());
    let first_edit: &'static [&'static str] =
        Box::leak(vec!["glyph", "set-sidebearings", "o", "--left", first].into_boxed_slice());
    let second_edit: &'static [&'static str] =
        Box::leak(vec!["glyph", "set-sidebearings", "o", "--left", second].into_boxed_slice());
    for font in [&ds, &twin] {
        cli(font, &installed, first_edit);
    }

    // What each step must show, from the CLI on the twin.
    let picture = dir.path().join("cli.png");
    let styles = expected(
        &twin,
        &installed,
        &picture,
        &["style:Regular", "style:Bold"],
    );
    let added_rows = [
        "style:Regular",
        "style:Bold",
        "before:1",
        "font:Alpha",
        copy_row,
        copy_named,
    ];
    let removed_rows = [
        "style:Regular",
        "before:1",
        "font:Alpha",
        copy_row,
        copy_named,
    ];
    let added = expected(&twin, &installed, &picture, &added_rows);
    // The copy is captioned by its folder; the same copy under the
    // person's caption is captioned as they wrote it.
    assert!(
        added.0.contains("Demo Regular (before): ") && added.0.contains("\nold: "),
        "{}",
        added.0
    );
    let removed = expected(&twin, &installed, &picture, &removed_rows);
    // With no row named, the CLI sets every style of the family: the rows
    // that the window opens with.
    let default = cli(
        &twin,
        &installed,
        &["render", "rows", TEXT, "--out", picture.to_str().unwrap()],
    );
    assert_eq!(
        default["rows"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| r["source"].as_str().unwrap())
            .collect::<Vec<_>>(),
        ["style:Regular", "style:Bold"]
    );
    // The agent's change, on the twin too.
    cli(&twin, &installed, second_edit);
    let after = expected(&twin, &installed, &picture, &removed_rows);
    assert_ne!(removed.0, after.0, "the change moves what the rows draw");
    let lines = |sources: &[&str]| -> String {
        sources
            .iter()
            .map(|s| ids::compare_text_row_line(s))
            .collect::<Vec<_>>()
            .join("\n")
    };

    let steps = vec![
        Step::OnlyOn(Platform::Linux, Box::new(Step::Press(ids::MENU_PRIMARY))),
        Step::Press(ids::MENU_COMPARE_TEXT),
        Step::ExpectPresent(ids::COMPARE_TEXT_WINDOW),
        // A screen reader reads every control by words for people, never by
        // the identifier that the test finds it by.
        Step::ExpectNotHeard(ids::COMPARE_TEXT_WINDOW),
        Step::ExpectNotHeard(ids::COMPARE_TEXT_TEXT),
        Step::ExpectNotHeard(ids::COMPARE_TEXT_SIZE),
        Step::ExpectNotHeard(ids::COMPARE_TEXT_SOURCE),
        Step::ExpectNotHeard(ids::COMPARE_TEXT_VALUE),
        Step::ExpectNotHeard(ids::COMPARE_TEXT_CHOOSE),
        Step::ExpectNotHeard(ids::COMPARE_TEXT_CAPTION),
        Step::ExpectNotHeard(ids::COMPARE_TEXT_ADD),
        Step::ExpectNotHeard(ids::COMPARE_TEXT_ROWS),
        Step::ExpectNotHeard(ids::COMPARE_TEXT_PICTURE),
        Step::ExpectNotHeard(ids::COMPARE_TEXT_CLOSE),
        Step::ExpectValue(
            ids::COMPARE_TEXT_ROWS,
            lines(&["style:Regular", "style:Bold"]),
        ),
        Step::Set(ids::COMPARE_TEXT_TEXT, TEXT.into()),
        Step::AwaitValue(ids::COMPARE_TEXT_PICTURE, styles.0),
        Step::ExpectValue(ids::COMPARE_TEXT_STATUS, styles.1),
        // The font one change ago.
        Step::Set(
            ids::COMPARE_TEXT_SOURCE,
            ids::compare_text_changes_item().into(),
        ),
        Step::Set(ids::COMPARE_TEXT_VALUE, "1".into()),
        Step::Press(ids::COMPARE_TEXT_ADD),
        // An installed font, by its name.
        Step::Set(
            ids::COMPARE_TEXT_SOURCE,
            ids::compare_text_font_item().into(),
        ),
        Step::Set(ids::COMPARE_TEXT_VALUE, "Alpha".into()),
        Step::Press(ids::COMPARE_TEXT_ADD),
        // A copy of the font, under the caption that names its folder, then
        // under a caption of the person's own.
        Step::Set(ids::COMPARE_TEXT_VALUE, copy_path.into()),
        Step::Press(ids::COMPARE_TEXT_ADD),
        Step::Set(ids::COMPARE_TEXT_VALUE, copy_path.into()),
        Step::Set(ids::COMPARE_TEXT_CAPTION, "old".into()),
        Step::Press(ids::COMPARE_TEXT_ADD),
        Step::ExpectValue(ids::COMPARE_TEXT_ROWS, lines(&added_rows)),
        Step::AwaitValue(ids::COMPARE_TEXT_PICTURE, added.0),
        Step::ExpectValue(ids::COMPARE_TEXT_STATUS, added.1),
        // The Bold row goes.
        Step::Press(leak(ids::compare_text_remove(1))),
        Step::ExpectValue(ids::COMPARE_TEXT_ROWS, lines(&removed_rows)),
        Step::AwaitValue(ids::COMPARE_TEXT_PICTURE, removed.0),
        // An agent moves o, and the open window sets the rows again.
        Step::Cli(second_edit),
        Step::AwaitValue(ids::COMPARE_TEXT_PICTURE, after.0),
        Step::ExpectValue(ids::COMPARE_TEXT_STATUS, after.1),
        Step::Press(ids::COMPARE_TEXT_CLOSE),
        Step::ExpectGone(ids::COMPARE_TEXT_WINDOW),
    ];
    let scenario = Scenario {
        name: "compare_text",
        font: Some(ds.clone()),
        steps,
        env: vec![(INSTALLED, installed.display().to_string())],
    };
    run(&scenario).unwrap_or_else(|e| panic!("{e:#}"));

    // Comparing changes nothing: the app's font took only the agent's
    // changes.
    assert_eq!(
        cli(&ds, &installed, &["history", "--limit", "1"])["entries"][0]["summary"],
        cli(&twin, &installed, &["history", "--limit", "1"])["entries"][0]["summary"]
    );
}
