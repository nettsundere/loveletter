//! Blackbox UI test of the Windows driver itself, through UI Automation.
//! These scenarios drive a small window of Windows' own controls
//! (`loveletter-test-window`) with the steps that every scenario uses, so
//! that a step that fails on the app is told apart from a driver that
//! cannot do it: finding by identifier, pressing, setting and reading
//! values, the focus and the Tab order, typed keys, a drag, frames and
//! places, the clipboard, a context menu, long work, a picture, and Quit.
//!
//! Run them in the Windows VM's desktop session with
//! `cargo xtask ui-windows windows_driver`.
#![cfg(all(feature = "ui", windows))]
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::sync::Mutex;

use loveletter_ui_blackbox::{Place, Scenario, Step, run_program, test_window_binary};
use loveletter_ui_driver::{Driver, PlatformDriver};
use loveletter_ui_ids as ids;

/// Keys go to the window in front, so two windows at once would type into
/// each other: the scenarios of this file take turns.
static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

fn run_on_the_test_window(name: &'static str, steps: Vec<Step>) {
    let _turn = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    let window = test_window_binary().unwrap_or_else(|e| panic!("{e:#}"));
    let scenario = Scenario {
        name,
        font: None,
        steps,
        env: Vec::new(),
    };
    run_program(&window, &scenario).unwrap_or_else(|e| panic!("{e:#}"));
}

fn s(text: &str) -> String {
    text.to_owned()
}

#[test]
fn the_driver_finds_presses_sets_and_reads_controls() {
    run_on_the_test_window(
        "windows_driver_controls",
        vec![
            // The window's value is its title, as Narrator reads it.
            Step::ExpectValue(ids::WINDOW_MAIN, s("Loveletter test window")),
            Step::ExpectValue("test-status", s("Not pressed yet")),
            Step::Press("test-press"),
            Step::ExpectValue("test-status", s("Pressed once")),
            Step::Press("test-press"),
            Step::ExpectValue("test-status", s("Pressed 2 times")),
            // Narrator reads the caption, never the identifier.
            Step::ExpectNotHeard("test-press"),
            Step::ExpectEnabled("test-press", true),
            Step::ExpectEnabled("test-not-now", false),
            // A text field takes a value, and the window hears of it.
            Step::Set("test-name", s("hello")),
            Step::ExpectValue("test-name", s("hello")),
            Step::ExpectValue("test-echo", s("Typed: hello")),
            // A check box toggles.
            Step::Press("test-bold"),
            Step::ExpectValue("test-status", s("Bold on")),
            // A drop-down list is set by choosing its item.
            Step::ExpectValue("test-style", s("Regular")),
            Step::Set("test-style", s("Italic")),
            Step::ExpectValue("test-style", s("Italic")),
            Step::ExpectPresent(ids::GLYPH_LIST),
        ],
    );
}

#[test]
fn the_driver_reads_the_clipboard_and_opens_a_context_menu() {
    run_on_the_test_window(
        "windows_driver_clipboard_and_menu",
        vec![
            // Copy puts text on the clipboard.
            Step::Press("test-copy"),
            Step::ExpectValue("test-status", s("Copied")),
            Step::ExpectClipboard(s("copied from the test window")),
            // A context menu asked for on a button reaches the window.
            Step::RightClick("test-press"),
            Step::ExpectValue("test-status", s("Menu for Press me")),
        ],
    );
}

#[test]
fn the_driver_drags_with_the_mouse() {
    run_on_the_test_window(
        "windows_driver_drag",
        vec![
            Step::Drag("test-drag", 30.0, 20.0),
            Step::ExpectValue("test-status", s("Dragged 30, 20")),
        ],
    );
}

#[test]
fn the_driver_waits_for_long_work() {
    run_on_the_test_window(
        "windows_driver_work",
        vec![
            // Work shows a line while it runs, and the line goes.
            Step::Press("test-work"),
            Step::AwaitWork("test-busy"),
            Step::ExpectGone("test-busy"),
            Step::ExpectValue("test-status", s("Work done")),
        ],
    );
}

#[test]
fn the_driver_follows_the_focus_and_types_keys() {
    run_on_the_test_window(
        "windows_driver_focus",
        vec![
            Step::Set("test-name", s("hello")),
            Step::Focus("test-name"),
            Step::ExpectFocused("test-name"),
            // Keys go to the control that has the focus.
            Step::Key("end"),
            Step::Key("x"),
            Step::ExpectValue("test-name", s("hellox")),
            Step::Key("shift+1"),
            Step::ExpectValue("test-name", s("hellox!")),
            Step::Key("backspace"),
            Step::ExpectValue("test-echo", s("Typed: hellox")),
            // Tab moves the focus in the order of the layout.
            Step::Key("tab"),
            Step::ExpectFocused("test-bold"),
            Step::Key("space"),
            Step::ExpectValue("test-status", s("Bold on")),
            Step::Key("shift+tab"),
            Step::ExpectFocused("test-name"),
        ],
    );
}

#[test]
fn the_driver_measures_where_controls_stand() {
    const SHOWN: &[&str] = &[
        "test-press",
        "test-status",
        "test-name",
        "test-echo",
        "test-bold",
        "test-not-now",
        "test-copy",
        "test-work",
        ids::MENU_QUIT,
        ids::GLYPH_LIST,
    ];
    run_on_the_test_window(
        "windows_driver_frames",
        vec![
            Step::ExpectLaidOut(ids::WINDOW_MAIN, SHOWN),
            Step::ExpectPlace(ids::WINDOW_MAIN, ids::GLYPH_LIST, Place::RightPane),
            Step::ExpectInView(ids::WINDOW_MAIN, "test-press"),
            Step::ExpectWidthAtLeast("test-name", 200.0),
            // A wider window lays its controls out again, and still fits them.
            Step::Resize(ids::WINDOW_MAIN, 760.0, 520.0),
            Step::ExpectWidthAtLeast("test-name", 300.0),
            Step::ExpectLaidOut(ids::WINDOW_MAIN, SHOWN),
            Step::ExpectPlace(ids::WINDOW_MAIN, ids::GLYPH_LIST, Place::RightPane),
            // An item far down a long list is found where it is.
            Step::ExpectInGrid("pane-item-50"),
        ],
    );
}

/// The parts of the driver that no step reaches: the picture of the
/// window, the tree that a failing scenario prints, and the app's own exit.
#[test]
fn the_driver_takes_a_picture_lists_the_tree_and_quits() {
    let _turn = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    let window = test_window_binary().unwrap_or_else(|e| panic!("{e:#}"));
    let driver = PlatformDriver::launch(&window, None, &[]).unwrap_or_else(|e| panic!("{e}"));
    let main = driver.find(ids::WINDOW_MAIN).unwrap();
    let frame = driver.frame(&main).unwrap();
    let picture = driver.screenshot().unwrap_or_else(|e| panic!("{e}"));
    assert!(
        (f64::from(picture.width()) - frame.width).abs() <= 1.0
            && (f64::from(picture.height()) - frame.height).abs() <= 1.0,
        "the picture is {}x{}, the window {frame}",
        picture.width(),
        picture.height()
    );
    // The window draws its controls: not every pixel has the background's colour.
    let first = *picture.get_pixel(picture.width() / 2, picture.height() / 2);
    assert!(
        picture.pixels().any(|p| *p != first),
        "the picture of the window is one colour"
    );
    let tree = driver.tree().unwrap();
    for id in ["test-press", "test-name", ids::MENU_QUIT] {
        assert!(
            tree.iter().any(|node| node.id == id),
            "the tree has no `{id}`: {tree:?}"
        );
    }
    assert!(driver.pid() > 0);
    let status = driver.quit().unwrap_or_else(|e| panic!("{e}"));
    assert!(status.success(), "the test window exited with {status}");
}
