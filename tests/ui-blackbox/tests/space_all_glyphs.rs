//! Blackbox UI test: Font > Space All Glyphs spaces the whole font, as
//! `font space` does, in one undo step. It stood in `spacing` beside the
//! Spacing & Kerning window; it has a file of its own so that an app that
//! has the menu item and not yet that window can prove it.
#![cfg(feature = "ui")]
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::{Path, PathBuf};

use loveletter_ui_blackbox::{Platform, Scenario, Step, run};
use loveletter_ui_ids as ids;
use serde_json::{Value, json};

fn cli_ok(font: Option<&Path>, args: &[&str]) -> Value {
    loveletter_ui_blackbox::cli_ok(font, args).unwrap_or_else(|e| panic!("{e:#}"))
}

fn new_font(dir: &Path) -> PathBuf {
    cli_ok(
        None,
        &[
            "font",
            "new",
            dir.to_str().unwrap(),
            "--family",
            "Demo",
            "--template",
            "latin-basic",
        ],
    );
    dir.join("Demo.designspace")
}

/// Open a menu item. On Linux the item is in the primary menu's popover.
fn open(item: &'static str) -> [Step; 2] {
    [
        Step::OnlyOn(Platform::Linux, Box::new(Step::Press(ids::MENU_PRIMARY))),
        Step::Press(item),
    ]
}

#[test]
fn space_all_glyphs_spaces_the_font_as_font_space_does() {
    let dir = tempfile::tempdir().unwrap();
    let ds = new_font(dir.path());
    cli_ok(Some(&ds), &["glyph", "derive", "--all"]);
    let mut steps = Vec::new();
    steps.extend(open(ids::MENU_SPACE_FONT));
    steps.push(Step::ExpectValueContains(
        ids::STATUS_LABEL,
        "Spaced".into(),
    ));
    // The spacing rule of the font is now the one that `font space` leaves.
    steps.push(Step::ExpectCli(
        &["font", "info"],
        "/spacing/tightness",
        json!(0.6),
    ));
    let scenario = Scenario {
        name: "space_all_glyphs",
        font: Some(ds.clone()),
        steps,
        env: Vec::new(),
    };
    run(&scenario).unwrap_or_else(|e| panic!("{e:#}"));
    let history = cli_ok(Some(&ds), &["history", "--limit", "1"]);
    assert!(
        history["entries"][0]["summary"]
            .as_str()
            .unwrap()
            .starts_with("space "),
        "{history}"
    );
}
