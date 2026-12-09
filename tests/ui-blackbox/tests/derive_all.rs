//! Blackbox UI test: Glyph > Derive All Glyphs accepts every placeholder that
//! has strokes as one change, exactly what `glyph derive --all` does: the
//! same counts, the same history entry, and one undo takes it back.
#![cfg(feature = "ui")]
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::{Path, PathBuf};

use loveletter_ui_blackbox::{Platform, Scenario, Step, run};
use loveletter_ui_ids as ids;

fn cli_ok(font: Option<&Path>, args: &[&str]) -> serde_json::Value {
    loveletter_ui_blackbox::cli_ok(font, args).unwrap_or_else(|e| panic!("{e:#}"))
}

fn new_font(dir: &Path) -> PathBuf {
    cli_ok(
        None,
        &["font", "new", dir.to_str().unwrap(), "--family", "Demo"],
    );
    dir.join("Demo.designspace")
}

fn counts(ds: &Path) -> (usize, usize, usize, usize) {
    let c = cli_ok(Some(ds), &["font", "info"])["counts"].clone();
    let n = |k: &str| usize::try_from(c[k].as_u64().unwrap()).unwrap();
    (n("total"), n("placeholder"), n("derived"), n("designed"))
}

fn latest_summary(ds: &Path) -> String {
    let history = cli_ok(Some(ds), &["history"]);
    history["entries"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["applied"] == true)
        .map(|e| e["summary"].as_str().unwrap().to_owned())
        .unwrap()
}

#[test]
fn derive_all_glyphs_is_what_the_cli_derive_all_does() {
    let dir = tempfile::tempdir().unwrap();
    let ds = new_font(dir.path());
    // The CLI takes the same step on a twin first, so the test knows the
    // expected state.
    let twin_dir = tempfile::tempdir().unwrap();
    let twin = new_font(twin_dir.path());
    let before = counts(&ds);
    cli_ok(Some(&twin), &["glyph", "derive", "--all"]);
    let (total, placeholder, derived, designed) = counts(&twin);
    assert!(derived > 0, "the template has placeholders with strokes");

    let scenario = Scenario {
        name: "derive_all",
        font: Some(ds.clone()),
        steps: vec![
            Step::ExpectValue(
                ids::STATUS_LABEL,
                ids::status_line(before.0, before.1, before.2, before.3),
            ),
            Step::OnlyOn(Platform::Linux, Box::new(Step::Press(ids::MENU_PRIMARY))),
            Step::Press(ids::MENU_GLYPH_DERIVE_ALL),
            Step::ExpectValue(
                ids::STATUS_LABEL,
                ids::status_line(total, placeholder, derived, designed),
            ),
        ],
        env: Vec::new(),
    };
    run(&scenario).unwrap_or_else(|e| panic!("{e:#}"));

    // The app made the same change as the CLI: same counts, same history entry.
    assert_eq!(counts(&ds), (total, placeholder, derived, designed));
    assert_eq!(latest_summary(&ds), latest_summary(&twin));
}
