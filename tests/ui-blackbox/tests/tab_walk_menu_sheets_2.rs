//! Blackbox UI test: the second third of the sheets that a menu item opens
//! by itself is walked with the Tab key. The table of commands names the
//! sheets, so the sheet of a new command joins one of the three files by
//! itself. `tab_walk_surfaces` says what the walk checks.
#![cfg(feature = "ui")]
#![allow(clippy::expect_used, clippy::unwrap_used)]

mod tab_walk_surfaces;

#[test]
fn the_second_third_of_the_menu_sheets_is_walked_with_tab() {
    let sheets = tab_walk_surfaces::menu_sheets();
    tab_walk_surfaces::walk_all(tab_walk_surfaces::part(sheets, 2, 3));
}
