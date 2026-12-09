//! Blackbox UI test: Font > Auto Kern kerns every pair from the shapes, in
//! one undo step, exactly as `kern auto` does. The CLI reads the same table.
//! A pair set in the Kern sheet counts as set by hand, so Auto Kern keeps it
//! and reports that. Auto Kern from Words does what `kern auto --words` does,
//! and keeps the pair too. Both run off the main thread, in a sheet that
//! shows the work, and Cancel there leaves the font as it was.
#![cfg(feature = "ui")]
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::Path;

use loveletter_ui_blackbox::{Platform, Scenario, Step, run};
use loveletter_ui_ids as ids;

fn cli_ok(font: Option<&Path>, args: &[&str]) -> serde_json::Value {
    loveletter_ui_blackbox::cli_ok(font, args).unwrap_or_else(|e| panic!("{e:#}"))
}

#[test]
fn the_font_menu_kerns_every_pair_as_the_cli_would() {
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
    cli_ok(Some(&ds), &["glyph", "derive", "--all"]);

    let scenario = Scenario {
        name: "auto_kern",
        font: Some(ds.clone()),
        steps: vec![
            // A pair set by hand in the Kern sheet...
            Step::OnlyOn(Platform::Linux, Box::new(Step::Press(ids::MENU_PRIMARY))),
            Step::Press(ids::MENU_KERN_SET),
            Step::Set(ids::KERN_SET_LEFT, "T".into()),
            Step::Set(ids::KERN_SET_RIGHT, "o".into()),
            Step::Set(ids::KERN_SET_VALUE, "-10".into()),
            Step::Press(ids::KERN_SET_APPLY),
            Step::ExpectCli(
                &["kern", "get", "T", "o"],
                "/by_hand",
                serde_json::Value::Bool(true),
            ),
            // ...stays after Auto Kern, which reports that it kept it.
            Step::OnlyOn(Platform::Linux, Box::new(Step::Press(ids::MENU_PRIMARY))),
            Step::Press(ids::MENU_AUTO_KERN),
            Step::AwaitWork(ids::AUTO_KERN_PROGRESS),
            Step::ExpectValueContains(ids::LAST_CHANGE_LABEL, "Kerned".into()),
            Step::ExpectValueContains(ids::LAST_CHANGE_LABEL, "kept 1 set by hand".into()),
            Step::ExpectCli(
                &["kern", "get", "T", "o"],
                "/value",
                serde_json::Value::from(-10.0),
            ),
            // From words: the sidebearings are set, and only the pairs that
            // occur in the words stay. The hand pair is still there.
            Step::OnlyOn(Platform::Linux, Box::new(Step::Press(ids::MENU_PRIMARY))),
            Step::Press(ids::MENU_AUTO_KERN_WORDS),
            Step::AwaitWork(ids::AUTO_KERN_PROGRESS),
            Step::ExpectValueContains(ids::LAST_CHANGE_LABEL, "from words".into()),
            Step::ExpectCli(
                &["kern", "get", "T", "o"],
                "/value",
                serde_json::Value::from(-10.0),
            ),
            Step::ExpectCli(
                &["kern", "get", "T", "o"],
                "/by_hand",
                serde_json::Value::Bool(true),
            ),
        ],
        env: Vec::new(),
    };
    run(&scenario).unwrap_or_else(|e| panic!("{e:#}"));

    // The CLI reads the kerning that the menu just wrote.
    assert!(
        cli_ok(Some(&ds), &["font", "qualities"])["kerning"]["pairs"]
            .as_u64()
            .unwrap()
            > 0
    );
    // The last change is the run from words, which spaces and kerns in one
    // step.
    let summary = cli_ok(Some(&ds), &["history", "--limit", "1"])["entries"][0]["summary"]
        .as_str()
        .unwrap()
        .to_owned();
    assert!(
        summary.contains("kern ") && summary.ends_with("from words"),
        "{summary}"
    );
}

/// A joined hand drawn with a broad nib, the same font that the Pen Advice
/// scenario uses. It has a few hundred letters, so spacing and kerning from
/// words takes seconds. That leaves time to press Cancel while the work is
/// under way.
const PEN: &str = r#"{"shape":"ellipse","width":110,"contrast":0.85,"angle_deg":50}"#;

#[test]
fn auto_kern_from_words_cancelled_leaves_the_font_as_it_was() {
    let dir = tempfile::tempdir().unwrap();
    let ds = loveletter_ui_blackbox::made_font(
        dir.path(),
        "Pen",
        "latin-cursive",
        &[
            &["glyph", "derive", "--all"],
            &["font", "set-style", "--pen", PEN],
        ],
    )
    .unwrap_or_else(|e| panic!("{e:#}"));
    let history = |ds: &Path| cli_ok(Some(ds), &["history"])["entries"].clone();
    let before = history(&ds);
    let newest = before[0]["id"].clone();

    let scenario = Scenario {
        name: "auto_kern_cancel",
        font: Some(ds.clone()),
        steps: vec![
            // The sheet shows that it is kerning while the work is under way,
            // and Cancel calls the work off. The font stays as it was.
            Step::OnlyOn(Platform::Linux, Box::new(Step::Press(ids::MENU_PRIMARY))),
            Step::Press(ids::MENU_AUTO_KERN_WORDS),
            Step::ExpectValue(ids::AUTO_KERN_PROGRESS, ids::auto_kern_progress_line(false)),
            Step::Press(ids::AUTO_KERN_CANCEL),
            Step::ExpectValue(ids::STATUS_LABEL, ids::auto_kern_cancelled_line()),
            Step::ExpectCli(&["history", "--limit", "1"], "/entries/0/id", newest),
        ],
        env: Vec::new(),
    };
    run(&scenario).unwrap_or_else(|e| panic!("{e:#}"));

    // Nothing was written: the history is as it was.
    assert_eq!(history(&ds), before);
}

/// Auto Kern kerns the style in view, and the line after it names the
/// family's other styles that are not kerned, as `kern auto` names them in
/// its reply (`other_styles`).
#[test]
fn auto_kern_names_the_styles_it_left_unkerned() {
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
    cli_ok(Some(&ds), &["glyph", "derive", "--all"]);
    cli_ok(Some(&ds), &["font", "add-style", "Bold"]);

    let scenario = Scenario {
        name: "auto_kern_styles",
        font: Some(ds.clone()),
        steps: vec![
            Step::OnlyOn(Platform::Linux, Box::new(Step::Press(ids::MENU_PRIMARY))),
            Step::Press(ids::MENU_AUTO_KERN),
            Step::AwaitWork(ids::AUTO_KERN_PROGRESS),
            Step::ExpectValueContains(ids::LAST_CHANGE_LABEL, "not kerned yet: Bold".into()),
            // The CLI says the same of the family, from the style in view.
            Step::ExpectCli(
                &["kern", "auto", "--dry-run"],
                "/other_styles/0/style",
                "Bold".into(),
            ),
            Step::ExpectCli(
                &["kern", "auto", "--dry-run"],
                "/other_styles/0/state",
                "stopped".into(),
            ),
        ],
        env: Vec::new(),
    };
    run(&scenario).unwrap_or_else(|e| panic!("{e:#}"));
}
