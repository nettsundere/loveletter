//! Blackbox UI test: the main window is walked with the Tab key, as a
//! person who uses the keyboard alone goes through it. The scenarios
//! `tab_walk_menu_sheets_*` and `tab_walk_other_*` walk the sheets and the
//! other windows; `tab_walk_surfaces` holds what they share and says what
//! the walk checks.
#![cfg(feature = "ui")]
#![allow(clippy::expect_used, clippy::unwrap_used)]

mod tab_walk_surfaces;

#[test]
fn the_main_window_is_walked_with_tab() {
    // The CLI answers before the app starts: a missing build fails here
    // with its own words.
    loveletter_ui_blackbox::cli_ok(None, &["version"]).unwrap_or_else(|e| panic!("{e:#}"));
    tab_walk_surfaces::walk_all(tab_walk_surfaces::main_window());
}
