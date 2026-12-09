//! Blackbox UI test: the second third of the windows and sheets that open
//! otherwise than by a menu item alone (a window, an alert, a sheet that
//! needs a font of its own) is walked with the Tab key. Their rows are in
//! `tab_walk_surfaces`, which also says what the walk checks.
#![cfg(feature = "ui")]
#![allow(clippy::expect_used, clippy::unwrap_used)]

mod tab_walk_surfaces;

#[test]
fn the_second_third_of_the_other_surfaces_is_walked_with_tab() {
    let surfaces = tab_walk_surfaces::other_surfaces();
    tab_walk_surfaces::walk_all(tab_walk_surfaces::part(surfaces, 2, 3));
}
