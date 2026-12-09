//! Blackbox UI test: the Font menu applies the suggested style and copies
//! the agent briefing. Applying does exactly what the CLI's `font suggest
//! --apply` does: it sets the style, monospace and the metrics that the new pen
//! needs. Copying gives exactly what `prompt` prints.
#![cfg(feature = "ui")]
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::Path;

use loveletter_ui_blackbox::{Platform, Scenario, Step, run};
use loveletter_ui_ids as ids;

fn cli_ok(font: Option<&Path>, args: &[&str]) -> serde_json::Value {
    loveletter_ui_blackbox::cli_ok(font, args).unwrap_or_else(|e| panic!("{e:#}"))
}

#[test]
fn the_font_menu_applies_the_suggestion_and_copies_the_briefing() {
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
    cli_ok(
        Some(&ds),
        &["font", "set-brief", "A bold monospace face for code."],
    );
    // The test draws a descender that the bold pen will push past the line, so
    // applying the suggestion must move the descender too, as the CLI does. The
    // template already has `p`, and the test redraws its stem to reach further down.
    cli_ok(
        Some(&ds),
        &[
            "glyph",
            "set-skeleton",
            "p",
            "--strokes",
            r#"[{"id":"stem","role":"stem","skeleton":"M 100 450 L 100 -220","end":{"kind":"round"}}]"#,
        ],
    );
    cli_ok(Some(&ds), &["glyph", "clear-pen", "p"]);
    let suggestion = cli_ok(Some(&ds), &["font", "suggest"]);
    assert_eq!(suggestion["monospace"], 600.0);
    assert!(
        suggestion["metrics"]["descender"].as_f64().unwrap() < -250.0,
        "{suggestion}"
    );

    let scenario = Scenario {
        name: "suggestion",
        font: Some(ds.clone()),
        steps: vec![
            Step::OnlyOn(Platform::Linux, Box::new(Step::Press(ids::MENU_PRIMARY))),
            Step::Press(ids::MENU_APPLY_SUGGESTION),
            Step::ExpectValue(ids::LAST_CHANGE_LABEL, "Applied the suggested style".into()),
            Step::OnlyOn(Platform::Linux, Box::new(Step::Press(ids::MENU_PRIMARY))),
            Step::Press(ids::MENU_COPY_BRIEFING),
            Step::ExpectValue(ids::LAST_CHANGE_LABEL, ids::briefing_copied().into()),
        ],
        env: Vec::new(),
    };
    run(&scenario).unwrap_or_else(|e| panic!("{e:#}"));

    let info = cli_ok(Some(&ds), &["font", "info"]);
    assert_eq!(info["monospace"], 600.0);
    assert_eq!(
        info["metrics"]["descender"],
        suggestion["metrics"]["descender"]
    );
    assert_eq!(
        info["style"]["pen"]["width"],
        suggestion["style"]["pen"]["width"]
    );
    assert_eq!(
        cli_ok(Some(&ds), &["history", "--limit", "1"])["entries"][0]["summary"],
        "apply suggested style"
    );
}
