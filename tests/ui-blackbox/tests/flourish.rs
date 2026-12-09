//! Blackbox UI test: Glyph › Add Flourish and Glyph › Remove Flourish do what
//! `glyph flourish` does.
//!
//! - The menu offers Add Flourish only for a glyph that takes a flourish: a
//!   capital (B), a letter with a turn under the baseline (g). It does not
//!   offer it for a letter that takes none (a), or for q, which would read
//!   as g.
//! - Add Flourish gives B a canopy and g an under-sweep, and the status row
//!   says so. The strokes are those that the CLI draws in a twin font.
//! - Remove Flourish is offered only while the glyph carries a flourish. It
//!   draws the glyph as it was before.
#![cfg(feature = "ui")]
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::{Path, PathBuf};

use loveletter_font::FlourishKind;
use loveletter_font::flourish::{Flourished, FlourishedGlyph};
use loveletter_ui_blackbox::{Platform, Scenario, Step, run};
use loveletter_ui_ids as ids;
use serde_json::{Value, json};

fn cli_ok(font: Option<&Path>, args: &[&str]) -> Value {
    loveletter_ui_blackbox::cli_ok(font, args).unwrap_or_else(|e| panic!("{e:#}"))
}

fn script_font(dir: &Path) -> PathBuf {
    loveletter_ui_blackbox::made_font(
        dir,
        "Flourish",
        "latin-cursive",
        &[&["glyph", "derive", "--all"]],
    )
    .unwrap_or_else(|e| panic!("{e:#}"))
}

fn strokes(font: &Path, glyph: &str) -> Value {
    cli_ok(Some(font), &["glyph", "show", glyph])["glyph"]["strokes"].clone()
}

/// What the status row says after one glyph was given a flourish
/// (`removed` false) or lost it.
fn line(glyph: &str, kind: FlourishKind, stroke: &str, removed: bool) -> String {
    let one = vec![FlourishedGlyph {
        glyph: glyph.to_owned(),
        kind,
        stroke: stroke.to_owned(),
    }];
    let (flourished, removed) = if removed {
        (Vec::new(), one)
    } else {
        (one, Vec::new())
    };
    ids::flourish_line(&Flourished {
        flourished,
        removed,
        unchanged: Vec::new(),
        skipped: Vec::new(),
        op: None,
    })
}

/// On Linux the Glyph items are in the primary menu's popover, and they are
/// in the accessibility tree only while the menu is open. The same press
/// closes the menu again after a look at an item.
fn menu_on_linux() -> Step {
    Step::OnlyOn(Platform::Linux, Box::new(Step::Press(ids::MENU_PRIMARY)))
}

/// Whether the two items are offered for the glyph in the field.
fn offered(add: bool, remove: bool) -> [Step; 4] {
    [
        menu_on_linux(),
        Step::ExpectEnabled(ids::MENU_GLYPH_FLOURISH, add),
        Step::ExpectEnabled(ids::MENU_GLYPH_REMOVE_FLOURISH, remove),
        menu_on_linux(),
    ]
}

fn choose(item: &'static str) -> [Step; 2] {
    [menu_on_linux(), Step::Press(item)]
}

#[test]
fn add_flourish_and_remove_flourish_do_what_glyph_flourish_does() {
    let dir = tempfile::tempdir().unwrap();
    let ds = script_font(dir.path());
    // The CLI first flourishes the same glyphs in a twin font.
    let twin_dir = tempfile::tempdir().unwrap();
    let twin = script_font(twin_dir.path());
    let plain_b = strokes(&twin, "B");
    let done = cli_ok(Some(&twin), &["glyph", "flourish", "B", "g"]);
    assert_eq!(
        done["flourished"],
        json!([
            {"glyph": "B", "kind": "canopy", "stroke": "canopy"},
            {"glyph": "g", "kind": "undersweep", "stroke": "body"},
        ]),
        "{done}"
    );
    let canopied_b = strokes(&twin, "B");
    let swept_g = strokes(&twin, "g");
    assert_ne!(plain_b, canopied_b);

    let mut steps = Vec::new();
    // A letter with nothing to flourish, and q, which would read as g.
    for plain in ["a", "q"] {
        steps.push(Step::Set(ids::EDITOR_GLYPH_FIELD, plain.into()));
        steps.extend(offered(false, false));
    }
    // A capital takes a canopy.
    steps.push(Step::Set(ids::EDITOR_GLYPH_FIELD, "B".into()));
    steps.extend(offered(true, false));
    steps.extend(choose(ids::MENU_GLYPH_FLOURISH));
    steps.extend([
        Step::ExpectValue(
            ids::STATUS_LABEL,
            line("B", FlourishKind::Canopy, "canopy", false),
        ),
        Step::ExpectCli(&["glyph", "show", "B"], "/glyph/strokes", canopied_b),
        Step::ExpectCli(&["history"], "/entries/0/summary", json!("flourish B")),
    ]);
    // It has the canopy now, so only Remove Flourish is offered.
    steps.extend(offered(false, true));
    steps.extend(choose(ids::MENU_GLYPH_REMOVE_FLOURISH));
    steps.extend([
        Step::ExpectValue(
            ids::STATUS_LABEL,
            line("B", FlourishKind::Canopy, "canopy", true),
        ),
        Step::ExpectCli(&["glyph", "show", "B"], "/glyph/strokes", plain_b),
    ]);
    steps.extend(offered(true, false));
    // A letter with a turn under the baseline takes an under-sweep.
    steps.push(Step::Set(ids::EDITOR_GLYPH_FIELD, "g".into()));
    steps.extend(offered(true, false));
    steps.extend(choose(ids::MENU_GLYPH_FLOURISH));
    steps.extend([
        Step::ExpectValue(
            ids::STATUS_LABEL,
            line("g", FlourishKind::Undersweep, "body", false),
        ),
        Step::ExpectCli(&["glyph", "show", "g"], "/glyph/strokes", swept_g),
    ]);
    steps.extend(offered(false, true));

    let scenario = Scenario {
        name: "flourish",
        font: Some(ds),
        steps,
        env: Vec::new(),
    };
    run(&scenario).unwrap_or_else(|e| panic!("{e:#}"));
}
