//! The windows and sheets that the apps open, as far as the table of
//! commands names them. A surface is a window, a sheet, an alert or a
//! popover: a place that holds the keyboard focus while it is up. The walk
//! with Tab (the scenarios `tab_walk*` among the blackbox UI scenarios) opens
//! each one and
//! goes through it with the keyboard.

use crate::command_controls::COMMAND_CONTROLS;

/// The endings of the name of a constant that names a surface.
pub const SURFACE_ENDINGS: [&str; 4] = ["_SHEET", "_WINDOW", "_ALERT", "_POPOVER"];

/// Whether a constant of this name names a surface.
pub fn names_a_surface(constant: &str) -> bool {
    constant == "WINDOW_MAIN"
        || SURFACE_ENDINGS
            .iter()
            .any(|ending| constant.ends_with(ending))
            // The menu named Window is no window.
            && !constant.starts_with("MENU_")
}

/// A surface that the walk with Tab does not open yet, and why.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NotWalked {
    /// The name of the surface's constant in this crate.
    pub constant: &'static str,
    /// The identifier of the surface.
    pub surface: &'static str,
    /// Why the walk does not open it yet.
    pub why: &'static str,
}

macro_rules! surfaces_not_walked {
    ($($constant:ident => $why:literal;)*) => {
        /// The surfaces that the walk with Tab does not open yet. This list
        /// only shrinks: a new surface is walked, never added here.
        pub const SURFACES_NOT_WALKED: &[NotWalked] = &[$(NotWalked {
            constant: stringify!($constant),
            surface: crate::$constant,
            why: $why,
        },)*];
    };
}

surfaces_not_walked! {
    // The six sheets that show the progress of long work, each with one
    // Cancel button. They close by themselves when the work ends, in less
    // time than a walk takes on a small font, and holding the font from
    // another process does not keep them up.
    AUTO_KERN_SHEET => "shows the progress of work and closes when the work ends, before a walk is through";
    JOIN_LETTERS_SHEET => "shows the progress of work and closes when the work ends, before a walk is through";
    NATURAL_VARIATION_SHEET => "shows the progress of work and closes when the work ends, before a walk is through";
    EVEN_COLOUR_SHEET => "shows the progress of work and closes when the work ends, before a walk is through";
    BALANCE_SHEET => "shows the progress of work and closes when the work ends, before a walk is through";
    COMPOSE_STALE_SHEET => "shows the progress of work and closes when the work ends, before a walk is through";
}

/// A surface that a menu item opens by itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MenuSurface {
    /// The identifier of the surface.
    pub surface: &'static str,
    /// The name of the surface's constant in this crate.
    pub surface_constant: &'static str,
    /// The identifier of the menu item that opens it.
    pub menu: &'static str,
    /// The name of the menu item's constant in this crate.
    pub menu_constant: &'static str,
}

/// Every surface that [`COMMAND_CONTROLS`] names as the place where a menu
/// item shows its command's reply, once each, in the order of that table. A
/// new command whose menu item opens a sheet joins this list by its row.
pub fn opened_by_a_menu() -> Vec<MenuSurface> {
    let mut surfaces: Vec<MenuSurface> = Vec::new();
    for row in COMMAND_CONTROLS {
        if row.control_constant.starts_with("MENU_")
            && names_a_surface(row.output_constant)
            && !surfaces.iter().any(|known| known.surface == row.output)
        {
            surfaces.push(MenuSurface {
                surface: row.output,
                surface_constant: row.output_constant,
                menu: row.control,
                menu_constant: row.control_constant,
            });
        }
    }
    surfaces
}
