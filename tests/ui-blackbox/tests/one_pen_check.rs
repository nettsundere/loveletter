//! Blackbox UI test: under one pen, Font › Check… lists an ideograph that
//! its style draws with another pen (`off_one_pen`), with the fix that the
//! review gives. It stood in `one_pen` beside the menu item; it has a file
//! of its own so that an app that has the item and not yet the Check window
//! can prove the item.
#![cfg(feature = "ui")]
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::{Path, PathBuf};

use loveletter_ui_blackbox::{Platform, Scenario, Step, run};
use loveletter_ui_ids as ids;
use serde_json::Value;

fn cli_ok(font: Option<&Path>, args: &[&str]) -> Value {
    loveletter_ui_blackbox::cli_ok(font, args).unwrap_or_else(|e| panic!("{e:#}"))
}

/// A Han font, as `font new` seeds it.
fn han_font(dir: &Path) -> PathBuf {
    cli_ok(
        None,
        &[
            "font",
            "new",
            dir.to_str().unwrap(),
            "--family",
            "Han",
            "--template",
            "cjk-basic",
        ],
    );
    dir.join("Han.designspace")
}

/// GNOME keeps the font's commands in the primary menu's popover.
fn open_menu_on_linux() -> Step {
    Step::OnlyOn(Platform::Linux, Box::new(Step::Press(ids::MENU_PRIMARY)))
}

/// The review's `off_one_pen` remark about `glyph`, as the CLI reports it.
fn off_one_pen(ds: &Path, glyph: &str) -> Value {
    let review = cli_ok(Some(ds), &["font", "review"]);
    review["glyphs"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|g| g["glyph"] == glyph)
        .flat_map(|g| g["findings"].as_array().unwrap().clone())
        .find(|f| f["code"] == "off_one_pen")
        .unwrap_or_else(|| panic!("the review reports {glyph}: {review}"))
}

#[test]
fn the_check_window_lists_an_ideograph_off_the_one_pen_with_its_fix() {
    let dir = tempfile::tempdir().unwrap();
    let ds = han_font(dir.path());
    // One pen, and then a pen scale that an agent stores on 一.
    cli_ok(Some(&ds), &["font", "weight-policy", "one-pen"]);
    cli_ok(
        Some(&ds),
        &["glyph", "set-pen-scale", "uni4E00", "--scale", "1.2"],
    );
    let finding = off_one_pen(&ds, "uni4E00");
    assert_eq!(finding["severity"], "medium", "{finding}");
    assert_eq!(
        finding["fix"],
        "glyph set-pen-scale uni4E00 --scale 1 (or font weight-policy one-pen: every ideograph of the style at once)",
        "{finding}"
    );
    // The row that the Check window shows for it, with its fix.
    let row = ids::check_line(
        "medium",
        "uni4E00",
        finding["message"].as_str().unwrap(),
        finding["fix"].as_str().unwrap(),
    );
    let steps = vec![
        open_menu_on_linux(),
        Step::Press(ids::MENU_CHECK),
        Step::ExpectPresent(ids::CHECK_SHEET),
        Step::ExpectValueContains(ids::CHECK_TABLE, row),
        Step::Press(ids::CHECK_CLOSE),
    ];
    run(&Scenario {
        name: "one_pen_check",
        font: Some(ds.clone()),
        steps,
        env: Vec::new(),
    })
    .unwrap_or_else(|e| panic!("{e:#}"));
}
