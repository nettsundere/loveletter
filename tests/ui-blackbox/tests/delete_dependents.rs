//! Blackbox UI test: Delete Glyph on a glyph that others are built on asks the
//! question that `glyph delete` refuses to go on without. The small ぁ is the
//! big あ placed smaller, so the app asks first before it deletes あ. Cancel
//! changes nothing, and Escape answers Cancel in English, Russian and Chinese
//! alike. Keep Them as Drawn does what `glyph delete --detach` does, and the
//! CLI sees exactly that state.
#![cfg(feature = "ui")]
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::Path;

use loveletter_ui_blackbox::{Platform, Scenario, Step, run};
use loveletter_ui_ids as ids;

/// CLI arguments that live as long as the scenario.
fn leak(args: Vec<&'static str>) -> &'static [&'static str] {
    Box::leak(args.into_boxed_slice())
}

fn cli_ok(font: Option<&Path>, args: &[&str]) -> serde_json::Value {
    loveletter_ui_blackbox::cli_ok(font, args).unwrap_or_else(|e| panic!("{e:#}"))
}

#[test]
fn delete_glyph_asks_before_leaving_glyphs_built_on_it_without_it() {
    let dir = tempfile::tempdir().unwrap();
    cli_ok(
        None,
        &[
            "font",
            "new",
            dir.path().to_str().unwrap(),
            "--family",
            "Kana",
            "--template",
            "kana-basic",
        ],
    );
    let ds = dir.path().join("Kana.designspace");
    let before = loveletter_ui_blackbox::glyph_counts(&ds).unwrap();
    let small = cli_ok(Some(&ds), &["glyph", "show", "uni3041"])["glyph"].clone();

    let mut scenario = Scenario {
        name: "delete_dependents",
        font: Some(ds.clone()),
        steps: vec![
            Step::Set(ids::EDITOR_GLYPH_FIELD, "uni3042".into()),
            Step::OnlyOn(Platform::Linux, Box::new(Step::Press(ids::MENU_PRIMARY))),
            Step::Press(ids::MENU_GLYPH_DELETE),
            Step::ExpectPresent(ids::DELETE_GLYPH_ALERT),
            Step::Press(ids::DELETE_GLYPH_CANCEL),
            // Cancel leaves the font as it was.
            Step::ExpectCli(
                &["glyph", "show", "uni3042"],
                "/glyph/name",
                serde_json::json!("uni3042"),
            ),
        ],
        env: Vec::new(),
    };
    // Escape answers Cancel too, in every language that the app is translated
    // into. AppKit gives Escape only to a button captioned with its own English
    // "Cancel".
    for (language, file, cancel) in [
        ("ru", "Файл", "Отменить"),
        ("zh-Hans", "文件", "取消"),
        ("en", "File", "Cancel"),
    ] {
        scenario.steps.extend([
            Step::Cli(leak(vec!["settings", "set", "language", language])),
            Step::OnlyOn(
                Platform::MacOs,
                Box::new(Step::ExpectValue(ids::MENU_FILE, file.into())),
            ),
            Step::OnlyOn(Platform::Linux, Box::new(Step::Press(ids::MENU_PRIMARY))),
            Step::Press(ids::MENU_GLYPH_DELETE),
            Step::ExpectPresent(ids::DELETE_GLYPH_ALERT),
            Step::OnlyOn(
                Platform::MacOs,
                Box::new(Step::ExpectValue(ids::DELETE_GLYPH_CANCEL, cancel.into())),
            ),
            // A Windows dialog takes Escape once the focus is inside it. The
            // app puts it on the first answer as the dialog opens, a moment
            // after the dialog shows; a key sent sooner went to the window.
            Step::OnlyOn(
                Platform::Windows,
                Box::new(Step::ExpectFocused(ids::DELETE_GLYPH_DETACH)),
            ),
            Step::Key("escape"),
            Step::ExpectGone(ids::DELETE_GLYPH_ALERT),
        ]);
    }
    scenario.steps.extend([
        Step::ExpectCli(
            &["glyph", "show", "uni3042"],
            "/glyph/name",
            serde_json::json!("uni3042"),
        ),
        Step::OnlyOn(Platform::Linux, Box::new(Step::Press(ids::MENU_PRIMARY))),
        Step::Press(ids::MENU_GLYPH_DELETE),
        Step::ExpectPresent(ids::DELETE_GLYPH_ALERT),
        Step::Press(ids::DELETE_GLYPH_DETACH),
        // あ is deleted. ぁ stays, and its part is drawn into it: it is no longer
        // a placeholder built on あ, but a glyph derived from its own strokes.
        Step::ExpectCli(
            &["glyph", "show", "uni3041"],
            "/glyph/components",
            serde_json::json!([]),
        ),
        Step::ExpectValue(
            ids::STATUS_LABEL,
            ids::status_line(
                before.total - 1,
                before.placeholder - 2,
                before.derived + 1,
                before.designed,
            ),
        ),
    ]);
    run(&scenario).unwrap_or_else(|e| panic!("{e:#}"));

    // The CLI sees what the app shows, and exactly what `glyph delete
    // uni3042 --detach` makes.
    let after = loveletter_ui_blackbox::glyph_counts(&ds).unwrap();
    assert_eq!(
        (
            after.total,
            after.placeholder,
            after.derived,
            after.designed
        ),
        (
            before.total - 1,
            before.placeholder - 2,
            before.derived + 1,
            before.designed
        )
    );
    let kept = cli_ok(Some(&ds), &["glyph", "show", "uni3041"])["glyph"].clone();
    assert_eq!(kept["outline"], small["outline"], "drawn as it stood");
    let history = cli_ok(Some(&ds), &["history"]);
    let entries = history["entries"].as_array().unwrap();
    assert_eq!(entries.len(), 1, "one change: {history}");
    assert_eq!(
        entries[0]["summary"],
        "delete glyph uni3042, keeping 1 glyph as drawn"
    );
    let problems = cli_ok(Some(&ds), &["check"])["problems"].clone();
    assert!(
        problems
            .as_array()
            .unwrap()
            .iter()
            .all(|p| p["code"] != "missing_reference"),
        "{problems}"
    );
}
