//! Blackbox UI test: an arrow key held on a handle is one change. A held key
//! repeats about thirty times a second; each press used to be a change of
//! its own, so Undo took a held move back one step at a time. The editor
//! shows the move while the key is down and stores it once it is let go, as
//! the change that `glyph move-handle` makes with the whole distance.
#![cfg(feature = "ui")]
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::Path;

use loveletter_ui_blackbox::{Scenario, Step, run};
use loveletter_ui_ids as ids;
use serde_json::json;

fn cli_ok(font: Option<&Path>, args: &[&str]) -> serde_json::Value {
    loveletter_ui_blackbox::cli_ok(font, args).unwrap_or_else(|e| panic!("{e:#}"))
}

fn leak(s: String) -> &'static str {
    Box::leak(s.into_boxed_str())
}

#[test]
fn a_held_arrow_key_is_one_change() {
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
    // `l` is one stem; its foot comes from the CLI.
    let stem = loveletter_ui_blackbox::stroke_handles(&ds, "l", "stem").unwrap();
    let foot = stem[1].clone();
    let cursor = cli_ok(Some(&ds), &["history"])["cursor"].as_u64().unwrap();
    let foot_id = leak(ids::handle_id("stem", 1));

    run(&Scenario {
        name: "held_arrow",
        font: Some(ds.clone()),
        steps: vec![
            Step::Set(ids::EDITOR_GLYPH_FIELD, "l".into()),
            Step::Press(ids::EDITOR_OPEN),
            Step::ExpectPresent(ids::EDITOR_WINDOW),
            Step::Press(foot_id),
            // A held key: the foot moves by one unit for each repeat, and
            // the whole move is one change. On X the server's timer makes
            // the repeats, so their number is close to ten, not exact.
            Step::HoldKey("right", 10),
            Step::ExpectCli(&["history"], "/cursor", json!(cursor + 1)),
            // A tap is one change too, as before.
            Step::Key("right"),
            Step::ExpectCli(&["history"], "/cursor", json!(cursor + 2)),
        ],
        env: Vec::new(),
    })
    .unwrap_or_else(|e| panic!("{e:#}"));

    // The held move is the change that the CLI makes with the whole
    // distance: one entry, whose summary moves the handle.
    let history = cli_ok(Some(&ds), &["history", "--limit", "2"]);
    let summaries: Vec<&str> = history["entries"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["summary"].as_str().unwrap())
        .collect();
    assert_eq!(summaries.len(), 2, "{history}");
    // The hold moved the foot by more than a tap does, and the tap by one
    // more unit, along x alone.
    let moved = loveletter_ui_blackbox::stroke_handles(&ds, "l", "stem").unwrap()[1].clone();
    assert!(moved.x >= foot.x + 3.0, "{} -> {}", foot.x, moved.x);
    assert!((moved.y - foot.y).abs() < 0.01, "{} -> {}", foot.y, moved.y);
}
