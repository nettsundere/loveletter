//! Blackbox UI test: the editor's review of a part shows what the glyphs
//! that place it show. The part `close` holds a stem that stops just over a
//! bar, and its own pen runs the two together. The glyph `light` places it
//! at three quarters of the pen, where the white between them reads as a
//! crack. The editor shows the review that `glyph review close` gives, the
//! crack where it is used among its remarks, in the same words.
#![cfg(feature = "ui")]
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::Path;

use loveletter_ui_blackbox::{Scenario, Step, run};
use loveletter_ui_ids as ids;
use serde_json::Value;

fn cli_ok(font: Option<&Path>, args: &[&str]) -> Value {
    loveletter_ui_blackbox::cli_ok(font, args).unwrap_or_else(|e| panic!("{e:#}"))
}

/// The remarks of a review as the editor shows them.
fn shown(review: &Value) -> String {
    let lines: Vec<String> = review["findings"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| {
            ids::review_line(
                f["severity"].as_str().unwrap(),
                f["message"].as_str().unwrap(),
            )
        })
        .collect();
    ids::review_value(&lines)
}

#[test]
fn the_editor_shows_a_crack_where_the_part_is_used() {
    let dir = tempfile::tempdir().unwrap();
    cli_ok(
        None,
        &[
            "font",
            "new",
            dir.path().to_str().unwrap(),
            "--family",
            "Used",
            "--template",
            "none",
        ],
    );
    let ds = dir.path().join("Used.designspace");
    cli_ok(
        Some(&ds),
        &[
            "font",
            "set-style",
            "--pen",
            r#"{"shape":"ellipse","width":60,"contrast":0.0}"#,
            "--rules",
            r#"{"terminal_default":{"kind":"butt"},"stem_scale":1.0,"hairline_ratio":1.0,"overshoot":10.0,"join_thinning":0.0}"#,
        ],
    );
    let stems = r#"[{"id":"bar","role":"crossbar","skeleton":"M 100 300 L 600 300"},{"id":"stem","role":"stem","skeleton":"M 350 700 L 350 330"}]"#;
    for args in [
        &["glyph", "new", "close", "--advance", "700"][..],
        &["glyph", "set-skeleton", "close", "--strokes", stems],
        &["glyph", "set-pen-scale", "close", "--scale", "1.25"],
        &[
            "glyph",
            "new",
            "light",
            "--unicode",
            "U+0041",
            "--advance",
            "700",
        ],
        &["glyph", "set-pen-scale", "light", "--scale", "0.75"],
        &["glyph", "add-part", "light", "close", "--at", "0,0"],
    ] {
        cli_ok(Some(&ds), args);
    }
    let no_reader = vec![(
        "LOVELETTER_OCR",
        dir.path().join("no-reader").display().to_string(),
    )];
    let review = cli_ok(Some(&ds), &["glyph", "review", "close"]);
    let codes: Vec<&str> = review["findings"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|f| f["code"].as_str())
        .collect();
    assert!(codes.contains(&"self_crowding_where_used"), "{review}");
    let want = shown(&review);
    assert!(want.contains("`light` (A)"), "{want}");
    run(&Scenario {
        name: "review_where_used",
        font: Some(ds.clone()),
        steps: vec![
            Step::Set(ids::EDITOR_GLYPH_FIELD, "close".into()),
            Step::Press(ids::EDITOR_OPEN),
            Step::ExpectPresent(ids::EDITOR_WINDOW),
            Step::AwaitValue(ids::EDITOR_REVIEW, want.clone()),
        ],
        env: no_reader,
    })
    .unwrap_or_else(|e| panic!("{e:#}"));
    // What the editor showed is what the CLI reports for the font it left.
    assert_eq!(
        shown(&cli_ok(Some(&ds), &["glyph", "review", "close"])),
        want
    );
}
