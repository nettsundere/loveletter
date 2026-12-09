//! Blackbox UI test: Undo and Redo bring the glyph that they changed into
//! view. An agent deletes the last glyph of a long grid. Undo in the app
//! puts the glyph back and scrolls the grid to it. (On macOS, only the cells
//! on screen are in the accessibility tree, so a cell that the test finds is
//! in view.) Redo removes the glyph again. At each step, the CLI reports the
//! same font. On Windows, the glyph then stays in view while the window is
//! made wider and narrower.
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
    loveletter_ui_blackbox::made_font(dir, "Demo", "latin-basic", &[])
        .unwrap_or_else(|e| panic!("{e:#}"))
}

fn leak(s: String) -> &'static str {
    Box::leak(s.into_boxed_str())
}

/// Open a menu item: on Linux it sits in the primary menu's popover.
fn open(item: &'static str) -> [Step; 2] {
    [
        Step::OnlyOn(Platform::Linux, Box::new(Step::Press(ids::MENU_PRIMARY))),
        Step::Press(item),
    ]
}

/// The last glyph of the latin-basic grid: its row is below the visible part
/// of the grid at any window size.
const LAST: &str = "ytilde";

/// Widths of the Windows app's window on both sides of the 768 pixels that
/// it opens at: six cells in a row of the grid, and four, for the five that
/// it opens with. Its height is the one that it opens at.
const WIDE: f64 = 960.0;
const NARROW: f64 = 640.0;
const HEIGHT: f64 = 522.0;

#[test]
fn undo_and_redo_scroll_the_grid_to_the_glyph_they_changed() {
    let dir = tempfile::tempdir().unwrap();
    let ds = new_font(dir.path());
    let n = loveletter_ui_blackbox::glyph_counts(&ds).unwrap();
    let whole = ids::status_line(n.total, n.placeholder, n.derived, n.designed);
    // The template's last glyph is a placeholder (its letter and a mark).
    let one_less = ids::status_line(n.total - 1, n.placeholder - 1, n.derived, n.designed);
    let cell = leak(ids::glyph_cell(LAST));

    let mut steps = vec![
        Step::ExpectValue(ids::STATUS_LABEL, whole.clone()),
        Step::Cli(&["glyph", "delete", LAST]),
        Step::ExpectValue(ids::STATUS_LABEL, one_less.clone()),
    ];
    // Undo puts the glyph back and brings it into view.
    steps.extend(open(ids::MENU_UNDO));
    steps.extend([
        Step::ExpectValue(ids::STATUS_LABEL, whole.clone()),
        Step::ExpectPresent(cell),
        // In view: inside the window, not below the visible part. GTK keeps
        // every cell in the tree, so only the cell's position shows that it
        // is on screen. A cell scrolled out of view has no position at all,
        // and the step fails.
        Step::ExpectInView(ids::WINDOW_MAIN, cell),
        Step::ExpectCli(&["glyph", "show", LAST], "/glyph/name", json!(LAST)),
    ]);
    // Redo removes the glyph again, and one more Undo shows it again.
    steps.extend(open(ids::MENU_REDO));
    steps.extend([
        Step::ExpectValue(ids::STATUS_LABEL, one_less),
        Step::ExpectGone(cell),
    ]);
    steps.extend(open(ids::MENU_UNDO));
    steps.extend([
        Step::ExpectValue(ids::STATUS_LABEL, whole),
        Step::ExpectPresent(cell),
        Step::ExpectInView(ids::WINDOW_MAIN, cell),
        Step::ExpectCli(&["glyph", "show", LAST], "/glyph/name", json!(LAST)),
    ]);
    // The glyph stays in view when the window's width changes: a wider grid
    // has more cells in a row, and a narrower one fewer. Each width is one
    // that changes the number of cells in a row of the Windows grid, and the
    // step before each look waits for the grid to take that width.
    // On Windows only: the macOS app scrolls to the glyph once and does not
    // look at it again after a resize, and the GTK app leaves the place to
    // GTK's grid. Nobody has yet checked what either does here.
    steps.extend(
        [
            Step::Resize(ids::WINDOW_MAIN, WIDE, HEIGHT),
            Step::ExpectWidthAtLeast(ids::GLYPH_LIST, WIDE - 100.0),
            Step::ExpectInView(ids::WINDOW_MAIN, cell),
            Step::Resize(ids::WINDOW_MAIN, NARROW, HEIGHT),
            Step::ExpectWidthAtMost(ids::GLYPH_LIST, NARROW),
            Step::ExpectInView(ids::WINDOW_MAIN, cell),
        ]
        .map(|step| Step::OnlyOn(Platform::Windows, Box::new(step))),
    );
    run(&Scenario {
        name: "undo_reveals",
        font: Some(ds.clone()),
        steps,
        env: Vec::new(),
    })
    .unwrap_or_else(|e| panic!("{e:#}"));

    // The CLI reports the same position in the history: the delete, undone.
    let history = cli_ok(Some(&ds), &["history", "--limit", "2"]);
    assert_eq!(history["cursor"], 0);
    assert_eq!(
        history["entries"][0]["summary"],
        format!("delete glyph {LAST}")
    );
}
