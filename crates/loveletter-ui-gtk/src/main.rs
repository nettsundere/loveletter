//! Native Linux shell for loveletter (GTK 4 + libadwaita). A thin view over
//! `loveletter-font`. It also builds and runs on macOS so the shell can be
//! developed there; the AT-SPI blackbox layer only exists on Linux. On
//! Windows it builds to a program that says where it runs.

#[cfg(not(windows))]
mod about;
#[cfg(not(windows))]
mod accessible_bounds;
#[cfg(not(windows))]
mod add_features;
#[cfg(not(windows))]
mod add_style;
#[cfg(not(windows))]
mod add_template;
#[cfg(not(windows))]
mod advance;
#[cfg(not(windows))]
mod alert;
#[cfg(not(windows))]
mod alternate;
#[cfg(not(windows))]
mod anchors;
#[cfg(not(windows))]
mod aperture;
#[cfg(not(windows))]
mod app;
#[cfg(not(windows))]
mod auto_kern;
#[cfg(not(windows))]
mod boxes;
#[cfg(not(windows))]
mod captions;
#[cfg(not(windows))]
mod check;
#[cfg(not(windows))]
mod code_ligatures;
#[cfg(not(windows))]
mod command_sheet;
#[cfg(not(windows))]
mod compare;
#[cfg(not(windows))]
mod compare_chars;
#[cfg(not(windows))]
mod compare_text;
#[cfg(not(windows))]
mod compose_han;
#[cfg(not(windows))]
mod compose_ligatures;
#[cfg(not(windows))]
mod compose_structure;
#[cfg(not(windows))]
mod draw;
#[cfg(not(windows))]
mod editor;
#[cfg(not(windows))]
mod even_colour;
#[cfg(not(windows))]
mod export;
#[cfg(not(windows))]
mod glyph_copy;
#[cfg(not(windows))]
mod grid;
#[cfg(not(windows))]
mod groups;
#[cfg(not(windows))]
mod hint_check;
#[cfg(not(windows))]
mod history;
#[cfg(not(windows))]
mod identifier;
#[cfg(not(windows))]
mod import_font;
#[cfg(not(windows))]
mod join_check;
#[cfg(not(windows))]
mod join_letters;
#[cfg(not(windows))]
mod kern;
#[cfg(not(windows))]
mod kern_voice;
#[cfg(not(windows))]
mod kerning_check;
#[cfg(not(windows))]
mod kerning_pairs;
#[cfg(not(windows))]
mod marks;
#[cfg(not(windows))]
mod masters;
#[cfg(not(windows))]
mod metrics;
#[cfg(not(windows))]
mod monospace;
#[cfg(not(windows))]
mod natural_variation;
#[cfg(not(windows))]
mod new_font;
#[cfg(not(windows))]
mod new_glyph;
#[cfg(not(windows))]
mod notes;
#[cfg(not(windows))]
mod overshoot;
#[cfg(not(windows))]
mod parts;
#[cfg(not(windows))]
mod pen_advice;
#[cfg(not(windows))]
mod placements;
#[cfg(not(windows))]
mod preview;
#[cfg(not(windows))]
mod preview_place;
#[cfg(not(windows))]
mod print_sample;
#[cfg(not(windows))]
mod proof;
#[cfg(not(windows))]
mod reading;
#[cfg(not(windows))]
mod rebuild;
#[cfg(not(windows))]
mod references;
#[cfg(not(windows))]
mod release_web;
#[cfg(not(windows))]
mod rename;
#[cfg(not(windows))]
mod reordering;
#[cfg(not(windows))]
mod settings;
#[cfg(not(windows))]
mod shaping;
#[cfg(not(windows))]
mod shortcuts;
#[cfg(not(windows))]
mod sidebearings;
#[cfg(not(windows))]
mod spacing;
#[cfg(not(windows))]
mod transform;
#[cfg(not(windows))]
mod unicodes;
#[cfg(not(windows))]
mod web_specimen;
#[cfg(not(windows))]
mod when;

fn main() {
    #[cfg(not(windows))]
    std::process::exit(app::run());

    // Windows gets an app of its own, in WinUI 3.
    #[cfg(windows)]
    {
        eprintln!("The Loveletter GTK UI runs on Linux and macOS, not on Windows.");
        std::process::exit(2);
    }
}
