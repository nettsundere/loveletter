//! Blackbox UI test: the main window's status row shows whether the font is
//! done, or names the first blocker and its command. It uses exactly the
//! words that `loveletter font score` prints as its first line. The row
//! updates as an agent moves the font toward its target.
#![cfg(feature = "ui")]
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::Path;

use loveletter_ui_blackbox::{Scenario, Step, run};
use loveletter_ui_ids as ids;

fn cli_ok(font: Option<&Path>, args: &[&str]) -> serde_json::Value {
    loveletter_ui_blackbox::cli_ok(font, args).unwrap_or_else(|e| panic!("{e:#}"))
}

fn score_line(ds: &Path) -> String {
    cli_ok(Some(ds), &["font", "score"])["line"]
        .as_str()
        .unwrap()
        .to_owned()
}

#[test]
fn the_status_row_shows_the_score_line_the_cli_prints() {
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
    let n = loveletter_ui_blackbox::glyph_counts(&ds).unwrap().total;
    // A polished font is the target: no remark tolerated.
    cli_ok(Some(&ds), &["font", "set-target", "--review", "none"]);

    // At each step, the window must show what the CLI prints.
    let fresh = score_line(&ds);
    assert!(fresh.starts_with("Not done: review has"), "{fresh}");
    assert!(fresh.ends_with("Next: glyph derive --all"), "{fresh}");

    // A twin font goes through the same steps in advance, so the expected
    // lines are known before the window opens.
    let twin_dir = tempfile::tempdir().unwrap();
    cli_ok(
        None,
        &[
            "font",
            "new",
            twin_dir.path().to_str().unwrap(),
            "--family",
            "Demo",
        ],
    );
    let twin = twin_dir.path().join("Demo.designspace");
    cli_ok(Some(&twin), &["font", "set-target", "--review", "none"]);
    cli_ok(Some(&twin), &["glyph", "derive", "--all"]);
    // Once accepted, the template still draws medium remarks that a `none`
    // target does not tolerate. Its stems are a tenth off the pen width, and
    // its math signs sit low. The review's order sets which remark the line
    // names first.
    let derived = score_line(&twin);
    assert!(derived.starts_with("Not done: review has"), "{derived}");
    // The owner of the brief decides that medium remarks are tolerable: done.
    cli_ok(Some(&twin), &["font", "set-target", "--review", "medium"]);
    let tolerated = score_line(&twin);
    assert_eq!(tolerated, "Done");

    let scenario = Scenario {
        name: "score",
        font: Some(ds.clone()),
        steps: vec![
            Step::ExpectValue(ids::STATUS_LABEL, ids::status_line(n, n, 0, 0)),
            Step::ExpectValue(ids::SCORE_LABEL, fresh),
            // An agent derives every glyph while the person watches, and the
            // row names the next blocker.
            Step::Cli(&["glyph", "derive", "--all"]),
            Step::ExpectValue(ids::SCORE_LABEL, derived),
            // The agent relaxes the target as the person asked: done.
            Step::Cli(&["font", "set-target", "--review", "medium"]),
            Step::ExpectValue(ids::SCORE_LABEL, tolerated),
        ],
        env: Vec::new(),
    };
    run(&scenario).unwrap_or_else(|e| panic!("{e:#}"));

    assert_eq!(score_line(&ds), "Done");
}
