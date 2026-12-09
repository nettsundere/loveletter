//! Blackbox UI test: Font › One Pen for Ideographs chooses what the font
//! aims at in the weight of its ideographs, as `font weight-policy` does.
//!
//! Checked, the font draws every ideograph with the style's pen: the review
//! then reports no dark or light spot, and Even the Colour is grey, because
//! levelling the colour would undo the choice. The same undo step removes
//! the pen scales that the template stored on its ideographs, and the status
//! line says how many. While a scale is stored again, the item is mixed, and
//! choosing it removes the scale. Unchecked, the font aims at an even colour
//! again.
//! Each press is one undo step, and after each step the CLI reports the
//! policy that the window shows.
#![cfg(feature = "ui")]
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::{Path, PathBuf};

use loveletter_ui_blackbox::{Platform, Scenario, Step, run};
use loveletter_ui_ids as ids;
use serde_json::{Value, json};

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

const POLICY: &[&str] = &["font", "weight-policy"];
/// 一, which cjk-basic draws at a pen scale of its own.
const ONE: &[&str] = &["glyph", "show", "uni4E00"];

#[test]
fn one_pen_for_ideographs_is_what_the_cli_font_weight_policy_does() {
    let dir = tempfile::tempdir().unwrap();
    let ds = han_font(dir.path());
    assert_eq!(cli_ok(Some(&ds), POLICY)["policy"], "even_colour");
    // The scales that choosing one pen removes, as a dry run lists them.
    let dry = cli_ok(
        Some(&ds),
        &["--dry-run", "font", "weight-policy", "one-pen"],
    );
    let cleared = dry["cleared"].as_array().unwrap().len();
    assert!(cleared > 500, "cjk-basic stores its shares: {dry}");
    let one_scale = cli_ok(Some(&ds), ONE)["glyph"]["pen_scale"].clone();
    assert!(one_scale.is_number(), "{one_scale}");

    let steps = vec![
        // A font that never chose aims at an even colour, so Even the Colour
        // is offered.
        open_menu_on_linux(),
        Step::ExpectEnabled(ids::MENU_EVEN_COLOUR, true),
        // One pen: `font weight-policy one-pen`, one undo step. Even the
        // Colour is grey now.
        // The same step removes the scales, and the status line counts them.
        Step::Press(ids::MENU_ONE_PEN),
        Step::ExpectValue(ids::LAST_CHANGE_LABEL, ids::one_pen_line(true, cleared, 0)),
        Step::ExpectCli(POLICY, "/policy", json!("one_pen")),
        Step::ExpectCli(POLICY, "/colour_checks", json!(false)),
        Step::ExpectCli(POLICY, "/off_the_pen", json!([])),
        Step::ExpectCli(ONE, "/glyph/pen_scale", Value::Null),
        open_menu_on_linux(),
        Step::ExpectEnabled(ids::MENU_EVEN_COLOUR, false),
        // Undo takes the choice and the scales back, and Redo makes it again.
        Step::Press(ids::MENU_UNDO),
        Step::ExpectCli(POLICY, "/policy", json!("even_colour")),
        Step::ExpectCli(ONE, "/glyph/pen_scale", one_scale.clone()),
        open_menu_on_linux(),
        Step::ExpectEnabled(ids::MENU_EVEN_COLOUR, true),
        Step::Press(ids::MENU_REDO),
        Step::ExpectCli(POLICY, "/policy", json!("one_pen")),
        Step::ExpectCli(ONE, "/glyph/pen_scale", Value::Null),
        // An agent stores a pen scale again. The item is mixed then, and
        // choosing it removes the scale and keeps one pen, as `font
        // weight-policy one-pen` does in a font that chose it before.
        Step::Cli(&["glyph", "set-pen-scale", "uni4E00", "--scale", "1.2"]),
        Step::ExpectCli(POLICY, "/off_the_pen/0/kind", json!("pen_scale")),
        open_menu_on_linux(),
        Step::Press(ids::MENU_ONE_PEN),
        Step::ExpectValue(ids::LAST_CHANGE_LABEL, ids::one_pen_line(true, 1, 0)),
        Step::ExpectCli(POLICY, "/policy", json!("one_pen")),
        Step::ExpectCli(ONE, "/glyph/pen_scale", Value::Null),
        // Pressing it again aims at an even colour: `font weight-policy
        // even-colour`.
        open_menu_on_linux(),
        Step::Press(ids::MENU_ONE_PEN),
        Step::ExpectValue(ids::LAST_CHANGE_LABEL, ids::one_pen_line(false, 0, 0)),
        Step::ExpectCli(POLICY, "/policy", json!("even_colour")),
        Step::ExpectCli(POLICY, "/band", json!([0.8, 1.25])),
    ];
    run(&Scenario {
        name: "one_pen",
        font: Some(ds.clone()),
        steps,
        env: Vec::new(),
    })
    .unwrap_or_else(|e| panic!("{e:#}"));

    // The history holds one change per press, with the names that the CLI
    // gives them.
    let history = cli_ok(Some(&ds), &["history"]);
    let summaries: Vec<&str> = history["entries"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|e| e["applied"] == true)
        .filter_map(|e| e["summary"].as_str())
        .take(2)
        .collect();
    assert_eq!(
        summaries,
        [
            "aim at an even colour for the ideographs",
            "draw every ideograph with one pen"
        ],
        "{history}"
    );
}
